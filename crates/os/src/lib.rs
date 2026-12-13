//! argv-only 命令模型与 OS 适配器。
//!
//! 执行层只接受 [`Command`]（program + argv），从不经过 shell。
//! 唯一例外是 [`RealOs`] 只读地跑一次登录 shell 取 PATH 与放行的 Homebrew / 代理变量
//! （GUI 启动时拿不到终端环境），输出只当作数据解析，不执行其中的任何内容。
//! [`Os`] 抽象让检测、执行与回滚都能在假适配器上回放测试。

mod command;
pub mod elevate;
mod error;
mod real;

#[cfg(feature = "fake")]
pub mod fake;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub use command::{Command, CommandOutput};
pub use error::OsError;
pub use real::RealOs;

/// 引擎看到的一切系统能力。真实实现是 [`RealOs`]，测试用 `fake::FakeOs`。
pub trait Os {
    /// 跑一条命令并等它结束。
    fn run(&self, command: &Command) -> Result<CommandOutput, OsError>;

    /// 同 [`Os::run`]，但可以中途取消：取消时杀掉子进程树（含它拉起的网络下载），
    /// 返回 `exit_code = None` 并带上已经产生的输出。默认实现忽略取消。
    fn run_cancellable(
        &self,
        command: &Command,
        cancel: &AtomicBool,
    ) -> Result<CommandOutput, OsError> {
        let _ = cancel;
        self.run(command)
    }

    /// 同 [`Os::run_cancellable`]，但把运行过程中新产生的输出块交给 `observe`。
    /// 输出只是数据：调用方决定展示多少，不得把它当成指令。默认实现不回调。
    ///
    /// `timeout` 是整条命令的墙钟上限：超时后杀掉子进程树并返回
    /// [`OsError::Timeout`]，调用方据此判失败并回滚。默认实现忽略超时。
    fn run_cancellable_watched(
        &self,
        command: &Command,
        cancel: &AtomicBool,
        timeout: Option<Duration>,
        observe: &mut dyn FnMut(&str),
    ) -> Result<CommandOutput, OsError> {
        let _ = (timeout, observe);
        self.run_cancellable(command, cancel)
    }

    /// 按 PATH 顺序返回所有同名可执行文件；找不到返回空。
    fn which(&self, name: &str) -> Vec<PathBuf>;

    /// 路径存在且可执行。
    fn is_executable(&self, path: &Path) -> bool;

    /// 把这条路径本身是符号链接的情况解析成真实文件；解析不了就原样返回。
    ///
    /// 父目录是符号链接不算：官方安装包常把版本目录链接成固定名字（`/usr/local/mysql`），
    /// 跟着走会把来源规则弄丢。包管理器归属按真实文件判断，PATH 里的一条链接不代表谁装的。
    fn resolve_link(&self, path: &Path) -> PathBuf;

    fn read_file(&self, path: &Path) -> Result<String, OsError>;
    fn write_file(&self, path: &Path, contents: &str) -> Result<(), OsError>;
    /// 删除文件；文件本来就不存在不算错误（回滚要幂等）。
    fn remove_file(&self, path: &Path) -> Result<(), OsError>;
    fn create_dir_all(&self, path: &Path) -> Result<(), OsError>;

    fn env_var(&self, name: &str) -> Option<String>;
    fn home_dir(&self) -> Option<PathBuf>;
    /// 临时目录的根，验证步骤的草稿文件写在它下面。
    fn temp_dir(&self) -> Result<PathBuf, OsError>;

    /// 以管理员身份跑一条命令。
    ///
    /// Windows 上走特权 helper：以 `runas` 重新启动自己，UAC 弹一次授权，
    /// 提权倒影进程只跑这一条 argv（协议见 [`elevate`]），结果从结果文件读回。
    /// 默认实现直接报「不支持」：Linux 的 manifest 本来就用 `pkexec` 表达提权，
    /// macOS 的 Homebrew 不需要。
    ///
    /// 只有「系统态写」这类步骤会用到；提权命令不流式输出（helper 一次性写回结果），
    /// 也不重试。
    fn run_elevated(
        &self,
        command: &Command,
        timeout: Option<Duration>,
    ) -> Result<CommandOutput, OsError> {
        let _ = (command, timeout);
        Err(OsError::ElevationUnavailable(
            "当前平台不支持提权助手；Linux 用 pkexec，macOS 不需要".into(),
        ))
    }

    /// 环境变量改完之后通知系统重新读一遍。
    ///
    /// Windows 上广播 `WM_SETTINGCHANGE`：注册表 PATH 改了，已经打开的程序不会自己知道。
    /// macOS / Linux 没有这个机制（改的是 shell 配置文件，新终端才读），默认什么都不做。
    fn notify_env_changed(&self) {}
}
