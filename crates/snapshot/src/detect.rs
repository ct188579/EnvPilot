use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use envpilot_knowledge::{
    managers::ManagerRules,
    manifest::Manifest,
    placeholder::{self, expand_command},
    Registry,
};
use envpilot_os::{CommandOutput, Os};

use crate::{
    model::{Candidate, Health, Snapshot, ToolSnapshot},
    parse::parse_version,
    platform,
};

/// 一次完整扫描：系统信息 + 每个 manifest 的工具快照。
///
/// 扫描只读，只跑版本探测；真验证（verify）属于安装流程，不在这里。
pub fn scan(os: &dyn Os, registry: &Registry) -> Snapshot {
    let system = platform::system_info(os);

    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    if let Some(prefix) = &system.homebrew_prefix {
        vars.insert("brew_prefix".to_string(), prefix.to_string_lossy().into_owned());
    }
    if let Some(home) = os.home_dir() {
        vars.insert("home".to_string(), home.to_string_lossy().into_owned());
    }

    let tools = registry
        .manifests()
        .map(|manifest| scan_tool(os, manifest, registry.manager_rules(), &vars))
        .collect();

    Snapshot { system, tools }
}

fn scan_tool(
    os: &dyn Os,
    manifest: &Manifest,
    rules: &ManagerRules,
    vars: &BTreeMap<String, String>,
) -> ToolSnapshot {
    let probed: Vec<Candidate> = collect_candidates(os, manifest, vars)
        .into_iter()
        .map(|candidate| probe(os, manifest, rules, vars, candidate))
        .collect();

    let Some(resolved) = probed.first() else {
        return ToolSnapshot {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            name_en: manifest.name_en.clone(),
            category: manifest.category,
            version: None,
            resolved_path: None,
            real_path: None,
            manager: None,
            on_path: false,
            health: Health::Absent,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        };
    };

    // 阴影：包管理器装的那份在 PATH 里，却被更靠前的同名二进制遮住。
    // 只比同名的二进制：`psql` 与 `postgres` 是两个名字，不能算互相遮挡。
    let shadowed_by = probed
        .iter()
        .find(|candidate| {
            candidate.on_path
                && candidate.path != resolved.path
                && candidate.path.file_name() == resolved.path.file_name()
                && candidate.manager == manifest.install.manager.snapshot_label()
        })
        .map(|hidden| {
            format!(
                "{}（{}，遮住 {} 的 {}）",
                resolved.path.display(),
                resolved.manager,
                hidden.manager,
                hidden.version.as_deref().unwrap_or("同名版本")
            )
        });

    let (health, note) = if let Some(error) = &resolved.probe_error {
        (Health::Error, Some(error.clone()))
    } else if resolved.version.is_none() {
        (Health::Warning, Some("无法从探测输出里解析版本".to_string()))
    } else if !resolved.on_path {
        (Health::Warning, Some("已安装但不在 PATH".to_string()))
    } else if shadowed_by.is_some() {
        (Health::Warning, None)
    } else {
        (Health::Ok, None)
    };

    ToolSnapshot {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        name_en: manifest.name_en.clone(),
        category: manifest.category,
        version: resolved.version.clone(),
        resolved_path: Some(resolved.path.clone()),
        real_path: Some(resolved.real_path.clone()),
        manager: Some(resolved.manager.clone()),
        on_path: resolved.on_path,
        health,
        shadowed_by,
        note,
        candidates: probed,
    }
}

/// PATH 命中在前，`search_dirs` 命中在后；同一个真实文件只留一条。
///
/// 两条 PATH 命中指向同一个文件时不是阴影，保留更靠前的那条。
fn collect_candidates(
    os: &dyn Os,
    manifest: &Manifest,
    vars: &BTreeMap<String, String>,
) -> Vec<(PathBuf, PathBuf, bool)> {
    let mut found: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    let mut push = |path: PathBuf, on_path: bool| {
        let real = os.resolve_link(&path);
        match found.iter_mut().find(|(_, seen, _)| *seen == real) {
            Some(existing) => existing.2 |= on_path,
            None => found.push((path, real, on_path)),
        }
    };

    for name in &manifest.detect.binaries {
        for path in os.which(name) {
            push(path, true);
        }
    }
    for dir in &manifest.detect.search_dirs {
        let Ok(dir) = placeholder::expand(dir, vars) else {
            continue;
        };
        for name in &manifest.detect.binaries {
            let path = Path::new(&dir).join(name);
            if os.is_executable(&path) {
                push(path, false);
            }
        }
    }
    found
}

fn probe(
    os: &dyn Os,
    manifest: &Manifest,
    rules: &ManagerRules,
    vars: &BTreeMap<String, String>,
    (path, real, on_path): (PathBuf, PathBuf, bool),
) -> Candidate {
    // 归属看真实文件：PATH 里的一条符号链接不代表是谁装的。
    let manager = rules.manager_of(&real.to_string_lossy(), vars).to_string();

    let mut scoped = vars.clone();
    scoped.insert("binary".to_string(), path.to_string_lossy().into_owned());
    let command = match expand_command(&manifest.detect.probe, &scoped) {
        Ok(command) => command,
        Err(err) => {
            return Candidate {
                path,
                real_path: real,
                manager,
                version: None,
                on_path,
                probe_error: Some(err.to_string()),
            }
        }
    };

    match os.run(&command) {
        Ok(output) => {
            let version = parse_version(manifest, &output);
            let probe_error = match (&version, output.success()) {
                (None, false) => Some(describe_failure(&output)),
                _ => None,
            };
            Candidate {
                path,
                real_path: real,
                manager,
                version,
                on_path,
                probe_error,
            }
        }
        Err(err) => Candidate {
            path,
            real_path: real,
            manager,
            version: None,
            on_path,
            probe_error: Some(err.to_string()),
        },
    }
}

fn describe_failure(output: &CommandOutput) -> String {
    let first_line = output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty());
    match (first_line, output.exit_code) {
        (Some(line), _) => line.to_string(),
        (None, Some(code)) => format!("退出码 {code}"),
        (None, None) => "进程被信号终止".to_string(),
    }
}
