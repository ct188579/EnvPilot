//! 风险分级与审批：执行前的准入检查。
//!
//! 只读与用户态写可以随计划直接执行；系统态写、破坏性、不可逆必须拿到
//! 用户对这一步的明确确认，执行前还要展示影响范围。

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 风险级从低到高排列，比较大小即比较风险。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RiskLevel {
    ReadOnly,
    UserWrite,
    SystemWrite,
    Destructive,
    Irreversible,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "只读",
            Self::UserWrite => "用户态写",
            Self::SystemWrite => "系统态写",
            Self::Destructive => "破坏性",
            Self::Irreversible => "不可逆",
        }
    }

    /// 系统态写、破坏性、不可逆：单独确认。
    pub fn needs_confirmation(self) -> bool {
        self >= Self::SystemWrite
    }
}

impl std::fmt::Display for RiskLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    /// 计划里这一步还没有被单独确认。
    None,
    /// 用户已经看过影响范围并确认。
    Confirmed,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PolicyError {
    #[error("{level}级步骤（{scope}）需要用户确认后才能执行")]
    NeedsConfirmation { level: RiskLevel, scope: String },
}

/// 执行前的准入检查。`scope` 是向用户展示的影响范围。
pub fn gate(level: RiskLevel, approval: Approval, scope: &str) -> Result<(), PolicyError> {
    if level.needs_confirmation() && approval != Approval::Confirmed {
        return Err(PolicyError::NeedsConfirmation {
            level,
            scope: scope.to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_risk_levels_run_without_a_separate_confirmation() {
        assert!(gate(RiskLevel::ReadOnly, Approval::None, "brew --prefix").is_ok());
        assert!(gate(RiskLevel::UserWrite, Approval::None, "brew install git").is_ok());
    }

    #[test]
    fn system_levels_need_an_explicit_confirmation() {
        for level in [
            RiskLevel::SystemWrite,
            RiskLevel::Destructive,
            RiskLevel::Irreversible,
        ] {
            assert_eq!(
                gate(level, Approval::None, "写 /etc/paths.d"),
                Err(PolicyError::NeedsConfirmation {
                    level,
                    scope: "写 /etc/paths.d".into(),
                })
            );
            assert!(gate(level, Approval::Confirmed, "写 /etc/paths.d").is_ok());
        }
    }

    #[test]
    fn risk_levels_are_ordered() {
        assert!(RiskLevel::ReadOnly < RiskLevel::UserWrite);
        assert!(RiskLevel::UserWrite < RiskLevel::SystemWrite);
        assert!(RiskLevel::SystemWrite < RiskLevel::Destructive);
        assert!(RiskLevel::Destructive < RiskLevel::Irreversible);
    }
}
