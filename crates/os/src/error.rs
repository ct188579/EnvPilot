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
    /// 用户在弹出的系统授权窗口里点了「否」。
    #[error("用户在系统授权窗口里取消了提权，这一步没有执行")]
    ElevationCancelled,
    /// 这台机器 / 这个平台上走不了提权助手。
    #[error("无法提权：{0}")]
    ElevationUnavailable(String),
    /// 提权进程起来了但没跑成，或没有留下可读的结果。
    #[error("提权执行失败：{0}")]
    ElevationFailed(String),
    #[error("假适配器没有为这条命令准备输出：{0}")]
    Unexpected(String),
}
