//! Diagnose 层：把快照里的症状映射到人工审核过的 playbook，产出一条带证据的结论。
//!
//! 匹配是确定性的：同一份快照、同一组 playbook，顺序与内容都一致。
//! 没有 playbook 覆盖的症状不在这里编原因，留给模型层处理长尾。

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use envpilot_evidence::{Evidence, EvidenceKind, Finding};
use envpilot_knowledge::Registry;
use envpilot_snapshot::{Health, Snapshot, ToolSnapshot};
use serde::{Deserialize, Serialize};
use thiserror::Error;

include!(concat!(env!("OUT_DIR"), "/embedded_playbooks.rs"));

#[derive(Debug, Error)]
pub enum DiagnoseError {
    #[error("读取 {file} 失败：{source}")]
    Io {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file} 解析失败：{source}")]
    Parse {
        file: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("{file} 不合法：{message}")]
    Invalid { file: String, message: String },
    #[error("playbook id `{0}` 重复")]
    Duplicate(String),
}

/// 快照里能识别的症状。没列在这里的情况不生成诊断。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Symptom {
    OffPath,
    Shadowed,
    ProbeFailed,
}

/// playbook 声明的、能由 planner 自动执行的修复方式；没声明就是只能人工处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RepairKind {
    /// 把二进制所在目录写进 shell 配置的 PATH。
    Path,
}

/// 症状 → 原因 → 修复。由人写、由人审，`tool` 为空时覆盖所有软件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Playbook {
    pub id: String,
    pub symptom: Symptom,
    #[serde(default)]
    pub tool: Option<String>,
    pub title: String,
    pub title_en: String,
    pub cause: String,
    pub cause_en: String,
    pub fix: String,
    pub fix_en: String,
    /// 可自动执行的修复；planner 只按这里声明的方式出计划。
    #[serde(default)]
    pub repair: Option<RepairKind>,
}

/// 仓库里全部 playbook，按 id 排序，保证匹配结果稳定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playbooks {
    entries: BTreeMap<String, Playbook>,
}

impl Playbooks {
    pub fn embedded() -> Result<Self, DiagnoseError> {
        let sources = EMBEDDED_PLAYBOOKS
            .iter()
            .map(|(stem, text)| (format!("playbooks/{stem}.toml"), (*stem).to_string(), (*text).to_string()))
            .collect();
        Self::build(sources)
    }

    pub fn load_from_dir(dir: &Path) -> Result<Self, DiagnoseError> {
        let mut paths: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|source| DiagnoseError::Io {
                file: dir.display().to_string(),
                source,
            })?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
            .collect();
        paths.sort();

        let mut sources = Vec::new();
        for path in paths {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_string();
            let text = fs::read_to_string(&path).map_err(|source| DiagnoseError::Io {
                file: path.display().to_string(),
                source,
            })?;
            // 与 manifest 一样：Windows 的 CRLF checkout 不该让 playbook 文本与内嵌版本不一致。
            let text = text.replace("\r\n", "\n");
            sources.push((path.display().to_string(), stem, text));
        }
        Self::build(sources)
    }

    fn build(sources: Vec<(String, String, String)>) -> Result<Self, DiagnoseError> {
        let mut entries = BTreeMap::new();
        for (file, stem, text) in sources {
            let playbook: Playbook =
                toml::from_str(&text).map_err(|source| DiagnoseError::Parse {
                    file: file.clone(),
                    source,
                })?;
            if playbook.id != stem {
                return Err(DiagnoseError::Invalid {
                    file,
                    message: format!("id `{}` 与文件名 `{stem}` 不一致", playbook.id),
                });
            }
            for (field, value) in [
                ("title", &playbook.title),
                ("title_en", &playbook.title_en),
                ("cause", &playbook.cause),
                ("cause_en", &playbook.cause_en),
                ("fix", &playbook.fix),
                ("fix_en", &playbook.fix_en),
            ] {
                if value.trim().is_empty() {
                    return Err(DiagnoseError::Invalid {
                        file,
                        message: format!("{field} 不能为空"),
                    });
                }
            }
            if playbook.tool.as_deref().is_some_and(|tool| tool.trim().is_empty()) {
                return Err(DiagnoseError::Invalid {
                    file,
                    message: "tool 留空就删掉这一行，不要写空字符串".to_string(),
                });
            }
            // path 修复只对「不在 PATH」和「被阴影遮住」有意义：两种都是把目标目录前置。
            if playbook.repair == Some(RepairKind::Path)
                && !matches!(playbook.symptom, Symptom::OffPath | Symptom::Shadowed)
            {
                return Err(DiagnoseError::Invalid {
                    file,
                    message: "path 修复只适用于 off-path 或 shadowed 症状".to_string(),
                });
            }
            let id = playbook.id.clone();
            if entries.insert(id.clone(), playbook).is_some() {
                return Err(DiagnoseError::Duplicate(id));
            }
        }
        Ok(Self { entries })
    }

    /// playbook 只能引用 `manifests/` 里已有的软件：按全平台的 id 判断，
    /// 因为 playbook 是跨平台文件（MySQL 的条目在 Windows 上没有清单也照样合法）。
    pub fn validate(&self, registry: &Registry) -> Result<(), DiagnoseError> {
        for playbook in self.entries.values() {
            if let Some(tool) = &playbook.tool {
                if !registry.known_ids().any(|id| id == tool) {
                    return Err(DiagnoseError::Invalid {
                        file: format!("playbooks/{}.toml", playbook.id),
                        message: format!("tool `{tool}` 不在 manifests 里"),
                    });
                }
            }
        }
        Ok(())
    }

    /// 指定软件优先，其次通用条目；同一优先级按 id 排序。
    pub fn find(&self, tool: &str, symptom: Symptom) -> Option<&Playbook> {
        let applies = |playbook: &Playbook| playbook.symptom == symptom;
        self.entries
            .values()
            .find(|playbook| playbook.tool.as_deref() == Some(tool) && applies(playbook))
            .or_else(|| {
                self.entries
                    .values()
                    .find(|playbook| playbook.tool.is_none() && applies(playbook))
            })
    }

    pub fn all(&self) -> impl Iterator<Item = &Playbook> {
        self.entries.values()
    }
}

/// 一条诊断：结论（playbook.title）加上快照证据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub tool: String,
    pub name: String,
    pub symptom: Symptom,
    pub playbook: String,
    pub title: String,
    pub title_en: String,
    pub cause: String,
    pub cause_en: String,
    pub fix: String,
    pub fix_en: String,
    /// 这条结论能不能自动修；`None` 表示只能按 `fix` 人工处理。
    pub repair: Option<RepairKind>,
    pub finding: Finding,
}

/// 快照里的症状，按「能不能用」而不是「装没装」判断。
pub fn symptom_of(tool: &ToolSnapshot) -> Option<Symptom> {
    match tool.health {
        Health::Absent | Health::Ok => None,
        Health::Error => Some(Symptom::ProbeFailed),
        Health::Warning if tool.version.is_some() && !tool.on_path => Some(Symptom::OffPath),
        Health::Warning if tool.shadowed_by.is_some() => Some(Symptom::Shadowed),
        Health::Warning => None,
    }
}

/// 逐个工具匹配 playbook；没有覆盖的症状不出诊断。
pub fn diagnose(snapshot: &Snapshot, playbooks: &Playbooks, home: Option<&str>) -> Vec<Diagnosis> {
    snapshot
        .tools
        .iter()
        .filter_map(|tool| diagnose_tool(tool, playbooks, home))
        .collect()
}

fn diagnose_tool(tool: &ToolSnapshot, playbooks: &Playbooks, home: Option<&str>) -> Option<Diagnosis> {
    let symptom = symptom_of(tool)?;
    let playbook = playbooks.find(&tool.id, symptom)?;
    let evidence = Evidence::new(
        EvidenceKind::Snapshot,
        format!("快照：{}", tool.id),
        &excerpt(tool),
        home,
    );
    let finding = Finding::new(playbook.title.clone(), vec![evidence]).ok()?;
    Some(Diagnosis {
        tool: tool.id.clone(),
        name: tool.name.clone(),
        symptom,
        playbook: playbook.id.clone(),
        title: playbook.title.clone(),
        title_en: playbook.title_en.clone(),
        cause: playbook.cause.clone(),
        cause_en: playbook.cause_en.clone(),
        fix: playbook.fix.clone(),
        fix_en: playbook.fix_en.clone(),
        repair: playbook.repair,
        finding,
    })
}

/// 证据摘录只写快照里的字段，不抄终端输出。
fn excerpt(tool: &ToolSnapshot) -> String {
    let mut lines = Vec::new();
    match (&tool.resolved_path, &tool.manager) {
        (Some(path), Some(manager)) => {
            lines.push(format!("解析路径：{}（{manager}）", path.display()))
        }
        (Some(path), None) => lines.push(format!("解析路径：{}", path.display())),
        (None, _) => lines.push("解析路径：无".to_string()),
    }
    lines.push(format!(
        "版本：{}",
        tool.version.as_deref().unwrap_or("无法解析")
    ));
    lines.push(format!("在 PATH 中：{}", if tool.on_path { "是" } else { "否" }));
    if let Some(shadowed) = &tool.shadowed_by {
        lines.push(format!("阴影：{shadowed}"));
    }
    if let Some(note) = &tool.note {
        lines.push(format!("备注：{note}"));
    }
    for candidate in &tool.candidates {
        lines.push(format!(
            "候选：{}（{}，{}，{}）",
            candidate.path.display(),
            candidate.manager,
            candidate.version.as_deref().unwrap_or("未知版本"),
            if candidate.on_path { "PATH" } else { "search_dirs" },
        ));
        if let Some(error) = &candidate.probe_error {
            lines.push(format!("探测报错：{error}"));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use envpilot_knowledge::Category;
    use envpilot_snapshot::{Candidate, SystemInfo};

    use super::*;

    fn candidate(path: &str, manager: &str, version: Option<&str>, on_path: bool) -> Candidate {
        Candidate {
            path: PathBuf::from(path),
            real_path: PathBuf::from(path),
            manager: manager.to_string(),
            version: version.map(str::to_string),
            on_path,
            probe_error: None,
        }
    }

    fn tool(id: &str, health: Health) -> ToolSnapshot {
        ToolSnapshot {
            id: id.to_string(),
            name: id.to_uppercase(),
            name_en: id.to_uppercase(),
            category: Category::Tool,
            version: Some("1.0.0".to_string()),
            resolved_path: Some(PathBuf::from(format!("/usr/local/{id}/bin/{id}"))),
            real_path: Some(PathBuf::from(format!("/usr/local/{id}/bin/{id}"))),
            manager: Some("官方安装包".to_string()),
            on_path: true,
            health,
            shadowed_by: None,
            note: None,
            candidates: vec![candidate(&format!("/usr/local/{id}/bin/{id}"), "官方安装包", Some("1.0.0"), true)],
        }
    }

    fn snapshot(tools: Vec<ToolSnapshot>) -> Snapshot {
        Snapshot {
            system: SystemInfo {
                os: "macos".to_string(),
                os_version: None,
                arch: "aarch64".to_string(),
                cpu: None,
                gpu: None,
                memory_bytes: None,
                disk_total_bytes: None,
                disk_free_bytes: None,
                homebrew_prefix: None,
            },
            tools,
        }
    }

    #[test]
    fn embedded_playbooks_load_and_reference_known_tools() {
        let playbooks = Playbooks::embedded().unwrap();
        playbooks.validate(&Registry::embedded().unwrap()).unwrap();
        assert_eq!(
            playbooks.find("mysql", Symptom::OffPath).map(|pb| pb.id.as_str()),
            Some("mysql-off-path")
        );
        assert_eq!(
            playbooks.find("python", Symptom::OffPath).map(|pb| pb.id.as_str()),
            Some("off-path")
        );
    }

    #[test]
    fn only_the_path_playbooks_declare_an_automatic_repair() {
        let playbooks = Playbooks::embedded().unwrap();
        let repair = |id: &str| {
            playbooks
                .all()
                .find(|playbook| playbook.id == id)
                .and_then(|playbook| playbook.repair)
        };
        assert_eq!(repair("off-path"), Some(RepairKind::Path));
        assert_eq!(repair("mysql-off-path"), Some(RepairKind::Path));
        assert_eq!(repair("probe-failed"), None);
        // 阴影也能自动修：把被遮住那份的目录前置到 PATH。
        assert_eq!(repair("shadowed-binary"), Some(RepairKind::Path));
    }

    #[test]
    fn a_path_repair_on_another_symptom_is_rejected() {
        let err = Playbooks::build(vec![(
            "playbooks/wrong.toml".to_string(),
            "wrong".to_string(),
            "id = \"wrong\"\nsymptom = \"probe-failed\"\nrepair = \"path\"\ntitle = \"标题\"\ntitle_en = \"Title\"\ncause = \"原因\"\ncause_en = \"Cause\"\nfix = \"修法\"\nfix_en = \"Fix\"\n".to_string(),
        )])
        .unwrap_err();
        assert!(matches!(err, DiagnoseError::Invalid { .. }), "{err}");
    }

    #[test]
    fn mysql_off_path_cites_snapshot_evidence() {
        let mut mysql = tool("mysql", Health::Warning);
        mysql.on_path = false;
        mysql.version = Some("9.7.4".to_string());
        mysql.resolved_path = Some(PathBuf::from("/usr/local/mysql/bin/mysql"));
        mysql.candidates = vec![candidate(
            "/usr/local/mysql/bin/mysql",
            "MySQL 官方安装包",
            Some("9.7.4"),
            false,
        )];

        let diagnoses = diagnose(&snapshot(vec![mysql]), &Playbooks::embedded().unwrap(), None);
        assert_eq!(diagnoses.len(), 1);
        let diagnosis = &diagnoses[0];
        assert_eq!(diagnosis.tool, "mysql");
        assert_eq!(diagnosis.symptom, Symptom::OffPath);
        assert_eq!(diagnosis.playbook, "mysql-off-path");
        assert_eq!(diagnosis.repair, Some(RepairKind::Path));
        assert_eq!(diagnosis.finding.evidence.len(), 1);
        let evidence = &diagnosis.finding.evidence[0];
        assert_eq!(evidence.kind, EvidenceKind::Snapshot);
        assert_eq!(evidence.source, "快照：mysql");
        assert!(evidence.excerpt.contains("/usr/local/mysql/bin/mysql"));
        assert!(evidence.excerpt.contains("在 PATH 中：否"));
    }

    #[test]
    fn tool_specific_playbook_wins_over_generic() {
        let playbooks = Playbooks::build(vec![
            (
                "playbooks/specific.toml".to_string(),
                "specific".to_string(),
                "id = \"specific\"\nsymptom = \"off-path\"\ntool = \"mysql\"\ntitle = \"专用\"\ntitle_en = \"Specific\"\ncause = \"原因\"\ncause_en = \"Cause\"\nfix = \"修法\"\nfix_en = \"Fix\"\n".to_string(),
            ),
            (
                "playbooks/generic.toml".to_string(),
                "generic".to_string(),
                "id = \"generic\"\nsymptom = \"off-path\"\ntitle = \"通用\"\ntitle_en = \"Generic\"\ncause = \"原因\"\ncause_en = \"Cause\"\nfix = \"修法\"\nfix_en = \"Fix\"\n".to_string(),
            ),
        ])
        .unwrap();
        assert_eq!(playbooks.find("mysql", Symptom::OffPath).unwrap().id, "specific");
        assert_eq!(playbooks.find("python", Symptom::OffPath).unwrap().id, "generic");
    }

    #[test]
    fn shadowed_tool_uses_generic_playbook() {
        let mut python = tool("python", Health::Warning);
        python.shadowed_by = Some(
            "/usr/local/bin/python3（系统自带，遮住 Homebrew 的 3.15.2）".to_string(),
        );

        let diagnoses = diagnose(&snapshot(vec![python]), &Playbooks::embedded().unwrap(), None);
        assert_eq!(diagnoses.len(), 1);
        assert_eq!(diagnoses[0].symptom, Symptom::Shadowed);
        assert_eq!(diagnoses[0].playbook, "shadowed-binary");
    }

    #[test]
    fn probe_failure_cites_the_probe_error() {
        let mut broken = tool("node", Health::Error);
        broken.candidates[0].version = None;
        broken.candidates[0].probe_error = Some("dyld: Library not loaded: libnode.dylib".to_string());

        let diagnoses = diagnose(&snapshot(vec![broken]), &Playbooks::embedded().unwrap(), None);
        assert_eq!(diagnoses.len(), 1);
        assert_eq!(diagnoses[0].symptom, Symptom::ProbeFailed);
        assert_eq!(diagnoses[0].playbook, "probe-failed");
        assert!(diagnoses[0].finding.evidence[0]
            .excerpt
            .contains("dyld: Library not loaded"));
    }

    #[test]
    fn healthy_and_absent_tools_get_no_diagnosis() {
        let diagnoses = diagnose(
            &snapshot(vec![tool("git", Health::Ok), tool("go", Health::Absent)]),
            &Playbooks::embedded().unwrap(),
            None,
        );
        assert!(diagnoses.is_empty());
    }

    #[test]
    fn playbook_tool_must_exist_in_manifests() {
        let playbooks = Playbooks::build(vec![(
            "playbooks/ghost.toml".to_string(),
            "ghost".to_string(),
            "id = \"ghost\"\nsymptom = \"off-path\"\ntool = \"nope\"\ntitle = \"幽灵\"\ntitle_en = \"Ghost\"\ncause = \"原因\"\ncause_en = \"Cause\"\nfix = \"修法\"\nfix_en = \"Fix\"\n".to_string(),
        )])
        .unwrap();
        let err = playbooks.validate(&Registry::embedded().unwrap()).unwrap_err();
        assert!(matches!(err, DiagnoseError::Invalid { .. }), "{err}");
    }

    #[test]
    fn id_must_match_file_name_and_fields_must_be_filled() {
        let err = Playbooks::build(vec![(
            "playbooks/other.toml".to_string(),
            "other".to_string(),
            "id = \"demo\"\nsymptom = \"shadowed\"\ntitle = \"标题\"\ntitle_en = \"Title\"\ncause = \"原因\"\ncause_en = \"Cause\"\nfix = \"修法\"\nfix_en = \"Fix\"\n".to_string(),
        )])
        .unwrap_err();
        assert!(matches!(err, DiagnoseError::Invalid { .. }), "{err}");

        let err = Playbooks::build(vec![(
            "playbooks/demo.toml".to_string(),
            "demo".to_string(),
            "id = \"demo\"\nsymptom = \"shadowed\"\ntitle = \"标题\"\ntitle_en = \"Title\"\ncause = \"原因\"\ncause_en = \"Cause\"\nfix = \"  \"\nfix_en = \"Fix\"\n".to_string(),
        )])
        .unwrap_err();
        assert!(matches!(err, DiagnoseError::Invalid { .. }), "{err}");
    }

    #[test]
    fn evidence_redacts_the_home_directory() {
        let mut tool = tool("mysql", Health::Warning);
        tool.on_path = false;
        tool.resolved_path = Some(PathBuf::from("/Users/chentao/mysql/bin/mysql"));
        tool.candidates = vec![candidate(
            "/Users/chentao/mysql/bin/mysql",
            "官方安装包",
            Some("9.7.4"),
            false,
        )];

        let diagnoses = diagnose(
            &snapshot(vec![tool]),
            &Playbooks::embedded().unwrap(),
            Some("/Users/chentao"),
        );
        let excerpt = &diagnoses[0].finding.evidence[0].excerpt;
        assert!(!excerpt.contains("/Users/chentao"));
        assert!(excerpt.contains("~/mysql/bin/mysql"));
    }
}
