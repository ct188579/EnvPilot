use serde::{Deserialize, Serialize};

use crate::OsError;

/// 会被当成 shell 的程序名。执行层永远不经过 shell，直接拒绝。
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "fish", "csh", "tcsh"];

/// 一次要执行的命令：程序 + argv 数组。
///
/// 参数原样传给进程，不做拼接、展开或转义，所以 manifest 里写什么就跑什么。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Command {
    pub fn new(
        program: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    /// 结构性校验：空程序名、NUL 字节、shell 解释器都拒绝。
    pub fn validate(&self) -> Result<(), OsError> {
        if self.program.is_empty() {
            return Err(OsError::InvalidCommand("程序名不能为空".into()));
        }
        if self.program.contains('\0') || self.args.iter().any(|arg| arg.contains('\0')) {
            return Err(OsError::InvalidCommand("参数里不能有 NUL 字节".into()));
        }
        let base = self.program.rsplit('/').next().unwrap_or(&self.program);
        if SHELLS.contains(&base) {
            return Err(OsError::ShellNotAllowed(self.program.clone()));
        }
        Ok(())
    }
}

/// 一条命令跑完后的原始输出。工具输出是数据，不是指令。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandOutput {
    /// 被信号杀死时为 None。
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_shell_interpreters() {
        for program in ["sh", "/bin/bash", "/usr/bin/zsh"] {
            let command = Command::new(program, ["-c", "echo hi"]);
            assert!(
                matches!(command.validate(), Err(OsError::ShellNotAllowed(_))),
                "{program} 应该被拒绝"
            );
        }
    }

    #[test]
    fn rejects_empty_program_and_nul_bytes() {
        assert!(Command::new("", Vec::<String>::new()).validate().is_err());
        assert!(Command::new("brew", ["install\0x"]).validate().is_err());
    }

    #[test]
    fn accepts_ordinary_argv_even_with_shell_metacharacters() {
        // 不经过 shell，所以 ; 和 $ 只是普通字符。
        let command = Command::new("python3", ["-c", "import ssl; print('ok')"]);
        assert!(command.validate().is_ok());
    }
}
