use thiserror::Error;

#[derive(Debug, Error)]
pub enum OsError {
    #[error("命令非法：{0}")]
    InvalidCommand(String),
    #[error("不允许通过 shell 执行：{0}")]
    ShellNotAllowed(String),
    #[error("无法启动 {program}：{source}")]
    Spawn {
        program: String,
        #[source]
        source: std::io::Error,
    },
    #[error("读取 {path} 失败：{source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("写入 {path} 失败：{source}")]
    Write {
        path: String,
        #[source]
        source: std::io::Error,
    },
    /// 命令在超时时间内没有结束；进程组已经被杀掉。
    #[error("{program} 超过 {seconds} 秒没有结束，已终止")]
    Timeout { program: String, seconds: u64 },
    #[error("假适配器没有为这条命令准备输出：{0}")]
    Unexpected(String),
}
