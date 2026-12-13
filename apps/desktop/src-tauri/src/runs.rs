//! 执行记录：每次执行尝试写一条到应用配置目录，重启后还在。
//!
//! 只存计划与结果，不存终端输出；读不出来时如实报错，不覆盖、不编数据。

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::execute::ExecutionView;

/// 最多保留的条数，超出后丢掉最旧的。
const LIMIT: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: u64,
    /// 开始时刻，Unix 毫秒。
    pub started_at: u64,
    pub execution: ExecutionView,
}

fn path(dir: &Path) -> PathBuf {
    dir.join("runs.json")
}

pub fn load(dir: &Path) -> Result<Vec<RunRecord>, String> {
    match fs::read_to_string(path(dir)) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|err| format!("runs.json 解析失败：{err}"))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(format!("读取 runs.json 失败：{err}")),
    }
}

fn save(dir: &Path, records: &[RunRecord]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("创建配置目录失败：{err}"))?;
    let text = serde_json::to_string_pretty(records).map_err(|err| err.to_string())?;
    let target = path(dir);
    let temp = target.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|err| format!("写 runs.json 失败：{err}"))?;
    fs::rename(&temp, &target).map_err(|err| format!("替换 runs.json 失败：{err}"))
}

/// 追加一条并裁到最近 [`LIMIT`] 条；id 取现有最大值加一，裁剪之后也不会撞号。
pub fn append(
    dir: &Path,
    started_at: u64,
    execution: ExecutionView,
) -> Result<Vec<RunRecord>, String> {
    let mut records = load(dir)?;
    let id = records.iter().map(|record| record.id).max().unwrap_or(0) + 1;
    records.push(RunRecord {
        id,
        started_at,
        execution,
    });
    if records.len() > LIMIT {
        records.drain(..records.len() - LIMIT);
    }
    save(dir, &records)?;
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execute::OutcomeView;
    use crate::rescue::{GoalView, PlanView};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("envpilot-runs-{name}"));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn execution(tool: &str) -> ExecutionView {
        ExecutionView {
            plan: PlanView {
                goal: GoalView {
                    action: "uninstall".to_string(),
                    tool: tool.to_string(),
                    version: None,
                    playbook: None,
                },
                steps: Vec::new(),
            },
            outcome: OutcomeView::Succeeded,
        }
    }

    #[test]
    fn missing_file_reads_as_empty_and_appends_persist() {
        let dir = temp_dir("roundtrip");
        assert_eq!(load(&dir).unwrap(), Vec::new());

        let records = append(&dir, 1, execution("git")).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, 1);
        append(&dir, 2, execution("mysql")).unwrap();

        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[1].started_at, 2);
        assert_eq!(loaded[1].execution.plan.goal.action, "uninstall");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_most_recent_records_are_kept_and_ids_stay_unique() {
        let dir = temp_dir("cap");
        for at in 0..(LIMIT as u64 + 5) {
            append(&dir, at, execution("git")).unwrap();
        }

        let records = load(&dir).unwrap();
        assert_eq!(records.len(), LIMIT);
        assert_eq!(records[0].id, 6, "最旧的 5 条应该被丢掉");
        assert_eq!(records[LIMIT - 1].id, LIMIT as u64 + 5);

        let next = append(&dir, 999, execution("git")).unwrap();
        assert_eq!(next[LIMIT - 1].id, LIMIT as u64 + 6);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_reported_and_left_alone() {
        let dir = temp_dir("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(path(&dir), "{not json").unwrap();

        let err = append(&dir, 1, execution("git")).unwrap_err();
        assert!(err.contains("解析失败"), "{err}");
        assert_eq!(fs::read_to_string(path(&dir)).unwrap(), "{not json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_serialize_camel_case() {
        let json = serde_json::to_value(RunRecord {
            id: 3,
            started_at: 7,
            execution: execution("git"),
        })
        .unwrap();
        assert_eq!(json["id"], 3);
        assert_eq!(json["startedAt"], 7);
        assert_eq!(json["execution"]["plan"]["goal"]["action"], "uninstall");
    }
}
