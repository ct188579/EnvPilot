//! 证据引用与脱敏。
//!
//! 每条诊断结论都必须带上证据（哪条命令的输出、哪个文件）；写日志或上报前
//! 统一走 [`redact`]，去掉家目录和常见凭据。

use std::sync::OnceLock;

use envpilot_os::CommandOutput;
use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum EvidenceError {
    #[error("结论必须至少引用一条证据")]
    MissingEvidence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EvidenceKind {
    CommandOutput,
    FileContents,
    Snapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Evidence {
    pub kind: EvidenceKind,
    /// 命令的 argv 行或文件路径；不含凭据。
    pub source: String,
    /// 已脱敏、已截断的原始输出片段。
    pub excerpt: String,
}

/// 证据摘录最多保留的字符数，避免把整份日志塞进结论。
const EXCERPT_LIMIT: usize = 500;

impl Evidence {
    pub fn command(source: impl Into<String>, output: &CommandOutput, home: Option<&str>) -> Self {
        let mut raw = output.stdout.trim_end().to_string();
        let stderr = output.stderr.trim_end();
        if !stderr.is_empty() {
            if !raw.is_empty() {
                raw.push('\n');
            }
            raw.push_str(stderr);
        }
        Self::new(EvidenceKind::CommandOutput, source, &raw, home)
    }

    pub fn file(path: impl Into<String>, contents: &str, home: Option<&str>) -> Self {
        Self::new(EvidenceKind::FileContents, path, contents, home)
    }

    pub fn new(
        kind: EvidenceKind,
        source: impl Into<String>,
        raw: &str,
        home: Option<&str>,
    ) -> Self {
        Self {
            kind,
            source: redact(&source.into(), home),
            excerpt: excerpt(raw, home),
        }
    }
}

fn excerpt(raw: &str, home: Option<&str>) -> String {
    let redacted = redact(raw, home);
    if redacted.chars().count() <= EXCERPT_LIMIT {
        return redacted;
    }
    let mut cut: String = redacted.chars().take(EXCERPT_LIMIT).collect();
    cut.push('…');
    cut
}

/// 一条结论：结论文字 + 至少一条证据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Finding {
    pub conclusion: String,
    pub evidence: Vec<Evidence>,
}

impl Finding {
    pub fn new(
        conclusion: impl Into<String>,
        evidence: Vec<Evidence>,
    ) -> Result<Self, EvidenceError> {
        if evidence.is_empty() {
            return Err(EvidenceError::MissingEvidence);
        }
        Ok(Self {
            conclusion: conclusion.into(),
            evidence,
        })
    }
}

/// 把家目录换成 `~`，并把常见的密钥形态换成 `***`。
pub fn redact(input: &str, home: Option<&str>) -> String {
    let mut text = match home {
        Some(home) if !home.is_empty() => input.replace(home, "~"),
        _ => input.to_string(),
    };
    for pattern in patterns() {
        text = pattern.replace_all(&text, "$1***").into_owned();
    }
    text
}

fn patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            r"(?i)((?:api[_-]?key|access[_-]?key|secret|token|password|passwd)\s*[=:]\s*)\S+",
            r"(?i)(authorization:\s*bearer\s+)\S+",
            r"(sk-[A-Za-z0-9_-]{12,})",
            r"(gh[pousr]_[A-Za-z0-9]{20,})",
        ]
        .map(|pattern| Regex::new(pattern).expect("内置脱敏正则必须合法"))
        .to_vec()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(stdout: &str, stderr: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(1),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }
    }

    #[test]
    fn a_finding_without_evidence_is_rejected() {
        assert_eq!(
            Finding::new("MySQL 没装", Vec::new()),
            Err(EvidenceError::MissingEvidence)
        );
    }

    #[test]
    fn command_evidence_keeps_stdout_and_stderr() {
        let evidence = Evidence::command(
            "mysql --version",
            &output("mysql  Ver 9.7.4\n", "Warning: my.cnf 缺失\n"),
            None,
        );
        assert_eq!(evidence.kind, EvidenceKind::CommandOutput);
        assert_eq!(evidence.excerpt, "mysql  Ver 9.7.4\nWarning: my.cnf 缺失");
    }

    #[test]
    fn redaction_removes_home_and_secrets() {
        let text = "PATH=/Users/chentao/bin\napi_key=sk-live-abcdefghijklmnop\nAuthorization: Bearer abc.def.ghi\ntoken: ghp_1234567890abcdefghijklmnop";
        let redacted = redact(text, Some("/Users/chentao"));
        assert!(!redacted.contains("/Users/chentao"));
        assert!(redacted.contains("~/bin"));
        assert!(!redacted.contains("sk-live"));
        assert!(!redacted.contains("abc.def.ghi"));
        assert!(!redacted.contains("ghp_1234"));
        assert!(redacted.contains("api_key=***"));
    }

    #[test]
    fn excerpt_is_capped() {
        let long = "x".repeat(EXCERPT_LIMIT + 100);
        let evidence = Evidence::file("/tmp/log.txt", &long, None);
        assert_eq!(evidence.excerpt.chars().count(), EXCERPT_LIMIT + 1);
        assert!(evidence.excerpt.ends_with('…'));
    }

    #[test]
    fn source_is_redacted_too() {
        let evidence = Evidence::file(
            "/Users/chentao/.npmrc",
            "registry=https://registry.npmjs.org/",
            Some("/Users/chentao"),
        );
        assert_eq!(evidence.source, "~/.npmrc");
    }
}
