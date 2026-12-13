//! 环境健康度：由快照确定性算出，不问模型。
//!
//! 只看已安装的工具能不能用：正常记满分，有隐患记一半，故障记零分。
//! 未安装不参与评分（没装不是故障）；一个已安装的工具都没有时不给分，不编一个数字出来。

use serde::{Deserialize, Serialize};

use crate::model::{Health, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthScore {
    /// 0–100；一个已安装的工具都没有时为 None。
    pub score: Option<u8>,
    pub ok: usize,
    pub warning: usize,
    pub error: usize,
    pub absent: usize,
}

pub fn health_score(snapshot: &Snapshot) -> HealthScore {
    let mut ok = 0;
    let mut warning = 0;
    let mut error = 0;
    let mut absent = 0;
    for tool in &snapshot.tools {
        match tool.health {
            Health::Ok => ok += 1,
            Health::Warning => warning += 1,
            Health::Error => error += 1,
            Health::Absent => absent += 1,
        }
    }

    let installed = ok + warning + error;
    let score = (installed > 0).then(|| ((ok * 2 + warning) * 50 / installed) as u8);

    HealthScore {
        score,
        ok,
        warning,
        error,
        absent,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use envpilot_knowledge::Category;

    use super::*;
    use crate::model::{SystemInfo, ToolSnapshot};

    fn snapshot(healths: &[Health]) -> Snapshot {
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
            tools: healths
                .iter()
                .enumerate()
                .map(|(index, health)| ToolSnapshot {
                    id: format!("tool-{index}"),
                    name: format!("工具 {index}"),
                    name_en: format!("Tool {index}"),
                    category: Category::Tool,
                    version: Some("1.0.0".to_string()),
                    resolved_path: Some(PathBuf::from(format!("/usr/local/bin/tool-{index}"))),
                    real_path: Some(PathBuf::from(format!("/usr/local/bin/tool-{index}"))),
                    manager: Some("Homebrew".to_string()),
                    on_path: true,
                    health: *health,
                    shadowed_by: None,
                    note: None,
                    candidates: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn everything_healthy_scores_full_marks() {
        let score = health_score(&snapshot(&[Health::Ok, Health::Ok, Health::Ok]));

        assert_eq!(score.score, Some(100));
        assert_eq!(score.ok, 3);
    }

    #[test]
    fn warnings_count_half_and_errors_count_zero() {
        let score = health_score(&snapshot(&[Health::Ok, Health::Warning, Health::Error]));

        assert_eq!(score.score, Some(50));
        assert_eq!(score.warning, 1);
        assert_eq!(score.error, 1);
    }

    #[test]
    fn absent_tools_do_not_affect_the_score() {
        let score = health_score(&snapshot(&[
            Health::Ok,
            Health::Absent,
            Health::Absent,
            Health::Absent,
        ]));

        assert_eq!(score.score, Some(100));
        assert_eq!(score.absent, 3);
    }

    #[test]
    fn nothing_installed_has_no_score() {
        let score = health_score(&snapshot(&[Health::Absent, Health::Absent]));

        assert_eq!(score.score, None);
        assert_eq!(score.absent, 2);
    }

    #[test]
    fn a_broken_tool_alone_scores_zero() {
        let score = health_score(&snapshot(&[Health::Error]));

        assert_eq!(score.score, Some(0));
    }
}
