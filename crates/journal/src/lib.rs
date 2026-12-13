//! 副作用记账。
//!
//! 每条会产生副作用的步骤在**执行之前**登记一条 [`Entry`]（含原值），
//! 回滚时按登记顺序的**逆序**执行。写文件记原内容，改环境变量记原值，
//! 装包这类操作记一条撤销命令。

use std::path::PathBuf;

use envpilot_os::Command;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Undo {
    /// 写文件前的内容；`None` 表示文件原本不存在，回滚时删除。
    RestoreFile {
        path: PathBuf,
        previous: Option<String>,
    },
    /// 用一条 argv 命令撤销，例如 `brew uninstall`。
    Run { command: Command },
    /// 用一条需要管理员的 argv 命令撤销，例如 Windows 上 `sc stop`。
    /// 回滚时同样走提权助手，不能因为「是回滚」就降级成普通执行。
    RunElevated { command: Command },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    /// 计划里的步骤 id，同一个计划内唯一。
    pub step: String,
    /// 给用户看的说明，例如「把 JAVA_HOME 改成 …」。
    pub summary: String,
    pub undo: Undo,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum JournalError {
    #[error("步骤 {0} 已经登记过 journal，不能重复")]
    DuplicateStep(String),
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Journal {
    entries: Vec<Entry>,
}

impl Journal {
    pub fn new() -> Self {
        Self::default()
    }

    /// 执行前登记。同一计划里同一步骤只允许登记一次，防止重复回滚。
    pub fn record(&mut self, entry: Entry) -> Result<(), JournalError> {
        if self.entries.iter().any(|existing| existing.step == entry.step) {
            return Err(JournalError::DuplicateStep(entry.step));
        }
        self.entries.push(entry);
        Ok(())
    }

    /// 回滚顺序：后执行的先回滚。
    pub fn rollback_order(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter().rev()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(step: &str) -> Entry {
        Entry {
            step: step.to_string(),
            summary: format!("{step} 的说明"),
            undo: Undo::RestoreFile {
                path: PathBuf::from("/tmp/example"),
                previous: None,
            },
        }
    }

    #[test]
    fn rollback_runs_in_reverse_order() {
        let mut journal = Journal::new();
        journal.record(entry("write-rc")).unwrap();
        journal.record(entry("edit-paths")).unwrap();
        journal.record(entry("install-git")).unwrap();

        let steps: Vec<&str> = journal
            .rollback_order()
            .map(|entry| entry.step.as_str())
            .collect();
        assert_eq!(steps, ["install-git", "edit-paths", "write-rc"]);
    }

    #[test]
    fn the_same_step_cannot_be_journalled_twice() {
        let mut journal = Journal::new();
        journal.record(entry("write-rc")).unwrap();
        assert_eq!(
            journal.record(entry("write-rc")),
            Err(JournalError::DuplicateStep("write-rc".into()))
        );
        assert_eq!(journal.len(), 1);
    }

    #[test]
    fn entries_round_trip_through_json() {
        let mut journal = Journal::new();
        journal
            .record(Entry {
                step: "install-jdk".into(),
                summary: "用 Homebrew 安装 JDK 21".into(),
                undo: Undo::Run {
                    command: Command::new("brew", ["uninstall", "openjdk@21"]),
                },
            })
            .unwrap();
        let json = serde_json::to_string(&journal).unwrap();
        let parsed: Journal = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, journal);
    }
}
