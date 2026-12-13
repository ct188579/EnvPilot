use std::{
    ffi::OsString,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use crate::{Command, CommandOutput, Os, OsError};

/// 从 Finder 启动时拿到的是 launchd 的最小环境，终端里的 nvm / Homebrew 路径与镜像配置都不在。
/// 只读地跑一次登录 shell 取它的 PATH 和下面这几个放行的变量，与进程环境合并后缓存一小段时间。
const LOGIN_PATH_MARKER: &str = "ENVPILOT_LOGIN_PATH=";
const LOGIN_ENV_MARKER: &str = "ENVPILOT_LOGIN_ENV:";
const LOGIN_PATH_TTL: Duration = Duration::from_secs(30);
const LOGIN_PATH_TIMEOUT: Duration = Duration::from_secs(5);

/// 只取这些名字：Homebrew 的镜像 / 代理与行为开关。终端里 `brew` 怎么走，应用里就怎么走。
/// 登录 shell 的输出仍是数据：只有名单里的名字会被采纳，值只当环境变量，不拼进命令。
const LOGIN_ENV_NAMES: &[&str] = &[
    "HOMEBREW_API_DOMAIN",
    "HOMEBREW_BOTTLE_DOMAIN",
    "HOMEBREW_NO_AUTO_UPDATE",
    "HOMEBREW_NO_ANALYTICS",
    "HOMEBREW_NO_INSTALL_CLEANUP",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
];

/// 取消时先 TERM 再等的宽限；超时就 KILL 整个进程组。
/// 只有 unix 的 `kill_tree` 用得上：Windows 上是直接杀进程树。
#[cfg(unix)]
const KILL_GRACE: Duration = Duration::from_millis(1000);

#[derive(Debug, Clone, Default)]
struct LoginEnv {
    path: Option<OsString>,
    vars: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
struct LoginShell {
    path: Option<Vec<PathBuf>>,
    vars: Vec<(String, String)>,
}

type EnvCache = Mutex<Option<(Instant, LoginEnv)>>;

/// 真实系统适配器：计划里的命令直接 spawn，不经过 shell。
/// 唯一的 shell 用途是读取登录 shell 的 PATH，输出只当作数据解析。
#[derive(Debug, Default, Clone, Copy)]
pub struct RealOs;

impl RealOs {
    fn run_watched(
        &self,
        command: &Command,
        cancel: &AtomicBool,
        timeout: Option<Duration>,
        observe: &mut dyn FnMut(&str),
    ) -> Result<CommandOutput, OsError> {
        command.validate()?;
        if cancel.load(Ordering::SeqCst) {
            return Ok(CommandOutput {
                exit_code: None,
                stdout: String::new(),
                stderr: String::new(),
            });
        }

        // 输出重定向到文件而不是管道：子进程写满管道就会阻塞，既等不到退出也读不到输出。
        let stdout_path = capture_path("stdout");
        let stderr_path = capture_path("stderr");
        let stdout_file = std::fs::File::create(&stdout_path).map_err(|source| OsError::Write {
            path: stdout_path.display().to_string(),
            source,
        })?;
        let stderr_file = match std::fs::File::create(&stderr_path) {
            Ok(file) => file,
            Err(source) => {
                discard_capture(&[&stdout_path]);
                return Err(OsError::Write {
                    path: stderr_path.display().to_string(),
                    source,
                });
            }
        };

        let mut process = std::process::Command::new(&command.program);
        process
            .args(&command.args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file));
        apply_login_env(&mut process);
        hide_console(&mut process);
        // 单独开一个进程组：取消时可以把 brew 拉起的 curl 一起杀掉，不留孤儿进程。
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            process.process_group(0);
        }
        let mut child = match process.spawn() {
            Ok(child) => child,
            Err(source) => {
                discard_capture(&[&stdout_path, &stderr_path]);
                return Err(OsError::Spawn {
                    program: command.program.clone(),
                    source,
                });
            }
        };

        let mut stdout_seen = 0u64;
        let mut stderr_seen = 0u64;
        let deadline = timeout.map(|limit| Instant::now() + limit);
        let exit_code = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) if cancel.load(Ordering::SeqCst) => {
                    #[cfg(unix)]
                    kill_tree(&mut child);
                    #[cfg(not(unix))]
                    {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    break None;
                }
                // 超时和取消一样要杀掉整棵进程树：brew 拉起的 curl 不能留在后台继续下载。
                Ok(None) if deadline.is_some_and(|at| Instant::now() >= at) => {
                    #[cfg(unix)]
                    kill_tree(&mut child);
                    #[cfg(not(unix))]
                    {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    stream_capture(&stdout_path, &mut stdout_seen, observe);
                    stream_capture(&stderr_path, &mut stderr_seen, observe);
                    discard_capture(&[&stdout_path, &stderr_path]);
                    return Err(OsError::Timeout {
                        program: command.program.clone(),
                        seconds: timeout.map_or(0, |limit| limit.as_secs()),
                    });
                }
                Ok(None) => {
                    stream_capture(&stdout_path, &mut stdout_seen, observe);
                    stream_capture(&stderr_path, &mut stderr_seen, observe);
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(source) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    discard_capture(&[&stdout_path, &stderr_path]);
                    return Err(OsError::Unexpected(format!(
                        "等待 {} 结束失败：{source}",
                        command.program
                    )));
                }
            }
        };
        // 命令结束后把剩下没读过的输出也交给观察者。
        stream_capture(&stdout_path, &mut stdout_seen, observe);
        stream_capture(&stderr_path, &mut stderr_seen, observe);

        let output = CommandOutput {
            exit_code,
            stdout: read_capture(&stdout_path),
            stderr: read_capture(&stderr_path),
        };
        discard_capture(&[&stdout_path, &stderr_path]);
        Ok(output)
    }
}

impl Os for RealOs {
    fn run(&self, command: &Command) -> Result<CommandOutput, OsError> {
        command.validate()?;
        let mut process = std::process::Command::new(&command.program);
        process.args(&command.args).stdin(Stdio::null());
        apply_login_env(&mut process);
        hide_console(&mut process);
        let output = process.output().map_err(|source| OsError::Spawn {
            program: command.program.clone(),
            source,
        })?;
        Ok(CommandOutput {
            exit_code: output.status.code(),
            stdout: decode_output(&output.stdout),
            stderr: decode_output(&output.stderr),
        })
    }

    fn run_cancellable(
        &self,
        command: &Command,
        cancel: &AtomicBool,
    ) -> Result<CommandOutput, OsError> {
        self.run_watched(command, cancel, None, &mut |_| {})
    }

    fn run_cancellable_watched(
        &self,
        command: &Command,
        cancel: &AtomicBool,
        timeout: Option<Duration>,
        observe: &mut dyn FnMut(&str),
    ) -> Result<CommandOutput, OsError> {
        self.run_watched(command, cancel, timeout, observe)
    }

    fn which(&self, name: &str) -> Vec<PathBuf> {
        if name.contains('/') || name.contains('\\') {
            let path = PathBuf::from(name);
            return if self.is_executable(&path) {
                vec![path]
            } else {
                Vec::new()
            };
        }
        let Some(path_var) = effective_path() else {
            return Vec::new();
        };
        // Windows 的可执行文件带后缀：按 PATHEXT 补齐；其它平台就是原名。
        let pathext = if cfg!(windows) {
            std::env::var("PATHEXT").ok()
        } else {
            None
        };
        let mut found: Vec<PathBuf> = Vec::new();
        for dir in std::env::split_paths(&path_var) {
            for candidate in which_candidates(&dir, name, pathext.as_deref()) {
                if self.is_executable(&candidate) && !found.contains(&candidate) {
                    found.push(candidate);
                }
            }
        }
        found
    }

    /// Windows 上以管理员身份跑一条命令：把绝对路径写进请求文件，
    /// 用 `runas` 重新启动自己（`--elevated-run`），再读回结果文件。
    /// 其它平台没有这条链路（Linux 的 manifest 用 `pkexec`，macOS 不需要）。
    fn run_elevated(
        &self,
        command: &Command,
        timeout: Option<Duration>,
    ) -> Result<CommandOutput, OsError> {
        #[cfg(not(windows))]
        {
            let _ = (command, timeout);
            Err(OsError::ElevationUnavailable(
                "当前平台不支持提权助手；Linux 用 pkexec，macOS 不需要".into(),
            ))
        }
        #[cfg(windows)]
        {
            use crate::elevate;
            // 提权进程的 PATH 与当前进程不同，先把程序名解析成绝对路径再交出去。
            let program = self.which(&command.program).into_iter().next().ok_or_else(|| {
                OsError::ElevationUnavailable(format!(
                    "找不到 {}，没法交给提权助手",
                    command.program
                ))
            })?;
            let absolute = Command::new(program.display().to_string(), command.args.clone());
            let request = elevate::ElevationRequest::new(&absolute)?;
            let request_path = elevate::request_path(&std::env::temp_dir(), next_sequence());
            let result_path = elevate::result_path(&request_path);
            elevate::write_request(&request, &request_path)?;

            let launched = windows_shell::execute_elevated(&request_path, timeout);
            let _ = std::fs::remove_file(&request_path);
            let exit_code = launched?;

            let outcome = elevate::read_result(&result_path);
            let _ = std::fs::remove_file(&result_path);
            match outcome {
                Ok(result) => Ok(result.into_output()),
                Err(error) => Err(OsError::ElevationFailed(format!(
                    "提权助手退出码 {exit_code}，没有留下结果：{error}"
                ))),
            }
        }
    }

    fn is_executable(&self, path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            // Windows 没有可执行位：是个文件就算能跑。
            meta.is_file()
        }
    }

    fn resolve_link(&self, path: &Path) -> PathBuf {
        let is_link = std::fs::symlink_metadata(path)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false);
        if !is_link {
            return path.to_path_buf();
        }
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    fn read_file(&self, path: &Path) -> Result<String, OsError> {
        std::fs::read_to_string(path).map_err(|source| OsError::Read {
            path: path.display().to_string(),
            source,
        })
    }

    fn write_file(&self, path: &Path, contents: &str) -> Result<(), OsError> {
        std::fs::write(path, contents).map_err(|source| OsError::Write {
            path: path.display().to_string(),
            source,
        })
    }

    fn remove_file(&self, path: &Path) -> Result<(), OsError> {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(OsError::Write {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), OsError> {
        std::fs::create_dir_all(path).map_err(|source| OsError::Write {
            path: path.display().to_string(),
            source,
        })
    }

    fn env_var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        // Windows 用 USERPROFILE；Git Bash 等环境也会设 HOME。
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    }

    fn temp_dir(&self) -> Result<PathBuf, OsError> {
        Ok(std::env::temp_dir())
    }

    fn notify_env_changed(&self) {
        #[cfg(windows)]
        windows_env::broadcast_setting_change();
    }
}

fn capture_path(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("envpilot-run-{}-{id}-{tag}", std::process::id()))
}

fn read_capture(path: &Path) -> String {
    std::fs::read(path)
        .map(|bytes| decode_output(&bytes))
        .unwrap_or_default()
}

/// 一个目录里要找的可执行文件名：Windows 按 PATHEXT 补后缀，其它平台就是原名。
fn which_candidates(dir: &Path, name: &str, pathext: Option<&str>) -> Vec<PathBuf> {
    let Some(pathext) = pathext else {
        return vec![dir.join(name)];
    };
    if Path::new(name).extension().is_some() {
        return vec![dir.join(name)];
    }
    let mut paths: Vec<PathBuf> = pathext
        .split(';')
        .map(str::trim)
        .filter(|ext| !ext.is_empty())
        .map(|ext| dir.join(format!("{name}{}", ext.to_lowercase())))
        .collect();
    paths.push(dir.join(name));
    paths
}

/// 命令输出统一在这里解码：先按 UTF-8，失败再按 GBK（Windows 的 cmd 默认代码页）。
fn decode_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, had_errors) = encoding_rs::GBK.decode(bytes);
    if !had_errors {
        return text.into_owned();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// 只读这次新追加的部分，不重复回调已经交出去的输出。
fn stream_capture(path: &Path, seen: &mut u64, observe: &mut dyn FnMut(&str)) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return;
    };
    if file.seek(SeekFrom::Start(*seen)).is_err() {
        return;
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() || bytes.is_empty() {
        return;
    }
    *seen += bytes.len() as u64;
    observe(&decode_output(&bytes));
}

fn discard_capture(paths: &[&Path]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

fn effective_login_env() -> LoginEnv {
    static CACHE: OnceLock<EnvCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut cached = cache.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some((at, env)) = cached.as_ref() {
        if at.elapsed() < LOGIN_PATH_TTL {
            return env.clone();
        }
    }
    let probed = login_shell();
    let env = LoginEnv {
        path: merge_paths(probed.path, std::env::var_os("PATH")),
        vars: probed.vars,
    };
    *cached = Some((Instant::now(), env.clone()));
    env
}

/// 子进程与 `which` 实际用的 PATH。
///
/// Windows 上安装器改的是注册表 PATH，已运行的进程看不到；这里每次重新读一遍
/// 注册表（只读、开销很小），装完的下一步和下一次扫描就能找到新命令。
fn effective_path() -> Option<OsString> {
    let env = effective_login_env();
    #[cfg(windows)]
    {
        let registry_paths: Option<Vec<PathBuf>> = windows_env::registry_path().map(|raw| {
            std::env::split_paths(&expand_percent_vars(&raw, |name| std::env::var(name).ok()))
                .collect()
        });
        if let Some(paths) = registry_paths {
            return merge_paths(Some(paths), env.path);
        }
    }
    env.path
}

/// 把登录 shell 里的 PATH 与放行变量交给子进程；终端里的配置在这里生效。
fn apply_login_env(process: &mut std::process::Command) {
    let env = effective_login_env();
    apply_env(process, &env);
}

fn apply_env(process: &mut std::process::Command, env: &LoginEnv) {
    if let Some(path) = effective_path() {
        process.env("PATH", path);
    }
    for (name, value) in &env.vars {
        process.env(name, value);
    }
}

/// Windows 上每条命令都可能弹一个控制台窗口；GUI 应用里要显式关掉。
/// 其它平台没有这回事，空实现。
fn hide_console(process: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = process;
    }
}

/// 展开 Windows 注册表 Path 里的 `%VAR%`；查不到就保留原样，不吞掉内容。
#[cfg_attr(not(windows), allow(dead_code))]
fn expand_percent_vars(input: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push('%');
            out.push_str(after);
            return out;
        };
        let name = &after[..end];
        match lookup(name) {
            Some(value) if !value.is_empty() => out.push_str(&value),
            _ => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// 提权请求文件的序号：同一进程里多次提权不能互相覆盖。
#[cfg(windows)]
fn next_sequence() -> u64 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// 以管理员身份启动自己，并等它结束。
///
/// `ShellExecuteExW` + `runas` 是 Windows 上不常驻管理员权限的提权方式：
/// 系统弹一次 UAC，用户点「是」才拿到管理员令牌；点「否」时系统返回 `ERROR_CANCELLED`。
/// 提权进程只跑请求文件里的那一条 argv，跑完把结果写回文件就退出。
#[cfg(windows)]
mod windows_shell {
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, TerminateProcess, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    use crate::{elevate::HELPER_FLAG, OsError};

    /// 等待提权的分片长度：UAC 授权可能要用户点一会儿，但超时仍要判失败。
    const SLICE: Duration = Duration::from_millis(100);
    /// `WaitForSingleObject` 的 WAIT_OBJECT_0 / WAIT_TIMEOUT。
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;

    pub fn execute_elevated(
        request: &Path,
        timeout: Option<Duration>,
    ) -> Result<u32, OsError> {
        let exe = std::env::current_exe().map_err(|error| {
            OsError::ElevationUnavailable(format!("拿不到当前可执行文件路径：{error}"))
        })?;
        // 请求路径可能带空格：参数整体加引号，由系统按命令行规则还原成两个参数。
        let params = format!("{HELPER_FLAG} \"{}\"", request.display());
        let verb = wide("runas");
        let file = wide(&exe.to_string_lossy());
        let parameters = wide(&params);

        // SAFETY: 结构体按 0 初始化后只填我们自己的字段，字符串缓冲区活得比调用久。
        let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = parameters.as_ptr();
        info.nShow = SW_HIDE;

        // SAFETY: info 的所有指针都指向上面活着的缓冲区。
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            let code = unsafe { GetLastError() };
            return Err(if code == ERROR_CANCELLED {
                OsError::ElevationCancelled
            } else {
                OsError::ElevationFailed(format!("系统没有启动提权助手（错误码 {code}）"))
            });
        }

        let deadline = timeout.map(|limit| Instant::now() + limit);
        loop {
            // SAFETY: 句柄来自上面成功的 ShellExecuteExW。
            let waited = unsafe { WaitForSingleObject(info.hProcess, SLICE.as_millis() as u32) };
            if waited == WAIT_OBJECT_0 {
                break;
            }
            if waited != WAIT_TIMEOUT {
                // SAFETY: 同一个句柄，只关一次。
                unsafe {
                    let _ = CloseHandle(info.hProcess);
                }
                return Err(OsError::ElevationFailed(format!(
                    "等待提权助手失败（结果码 {waited}）"
                )));
            }
            if deadline.is_some_and(|at| Instant::now() >= at) {
                // SAFETY: 超时后结束提权进程；句柄随后关闭。
                unsafe {
                    let _ = TerminateProcess(info.hProcess, 1);
                    let _ = CloseHandle(info.hProcess);
                }
                return Err(OsError::Timeout {
                    program: exe.display().to_string(),
                    seconds: timeout.map_or(0, |limit| limit.as_secs()),
                });
            }
        }

        let mut code: u32 = 0;
        // SAFETY: 进程已结束，句柄仍然有效，取退出码后关闭。
        let got = unsafe { GetExitCodeProcess(info.hProcess, &mut code) };
        // SAFETY: 同一个句柄，只关一次。
        unsafe {
            let _ = CloseHandle(info.hProcess);
        }
        if got == 0 {
            return Err(OsError::ElevationFailed("读不到提权助手的退出码".into()));
        }
        Ok(code)
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

/// 只读 Windows 注册表：安装器把新目录写进用户 / 系统 PATH，已运行的进程要重读才知道。
#[cfg(windows)]
mod windows_env {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    /// 广播 `WM_SETTINGCHANGE`：已经打开的程序收到后才会重新读环境变量。
    ///
    /// 只影响「别的程序什么时候看到新 PATH」，EnvPilot 自己每次 spawn 都重读注册表。
    /// 用 `SMTO_ABORTIFHUNG` + 1 秒上限：有程序卡住时不能把 EnvPilot 一起挂起。
    pub fn broadcast_setting_change() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
        };

        let param: Vec<u16> = "Environment\0".encode_utf16().collect();
        let mut result = 0usize;
        // SAFETY: 参数都是本进程内的有效指针 / 常量；超时上限保证不会无限等待。
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                param.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                1000,
                &mut result,
            );
        }
    }

    pub fn registry_path() -> Option<String> {
        let user = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Environment")
            .ok()
            .and_then(|key| key.get_value::<String, _>("Path").ok());
        let machine = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
            .ok()
            .and_then(|key| key.get_value::<String, _>("Path").ok());
        if user.is_none() && machine.is_none() {
            return None;
        }
        Some(
            [user, machine]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(";"),
        )
    }
}

/// 取消时先礼后兵：TERM 整个进程组，等一小会儿，再 KILL 兜底。
/// 只杀直接子进程会把 brew 拉起的 curl 留在后台继续下载。
#[cfg(unix)]
fn kill_tree(child: &mut std::process::Child) {
    let group = -(child.id() as i32);
    unsafe {
        libc::kill(group, libc::SIGTERM);
    }
    let deadline = Instant::now() + KILL_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => break,
        }
    }
    // 直接子进程退出了，同组的孙进程可能还在；补一刀再回收。
    unsafe {
        libc::kill(group, libc::SIGKILL);
    }
    let _ = child.wait();
}

/// 终端里的路径优先，进程自带的路径补齐；空段与重复目录丢掉。
fn merge_paths(login: Option<Vec<PathBuf>>, process: Option<OsString>) -> Option<OsString> {
    let process_dirs = process
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in login.unwrap_or_default().into_iter().chain(process_dirs) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        if seen.insert(dir.clone()) {
            dirs.push(dir);
        }
    }
    if dirs.is_empty() {
        return None;
    }
    std::env::join_paths(dirs).ok()
}

/// 只认 zsh / bash 的交互登录 shell；其它 shell 原样退回进程环境。
fn login_shell() -> LoginShell {
    // Windows 没有 Unix 登录 shell，直接用进程环境。
    if cfg!(windows) {
        return LoginShell::default();
    }
    let shell = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
    let Some(name) = shell.file_name().map(|name| name.to_string_lossy().into_owned()) else {
        return LoginShell::default();
    };
    if !matches!(name.as_str(), "zsh" | "bash") {
        return LoginShell::default();
    }

    // 逐行带标记输出，rc 自己的输出混进来也能按行过滤掉。
    let mut script = String::from("builtin printf 'ENVPILOT_LOGIN_PATH=%s\\n' \"$PATH\"");
    for variable in LOGIN_ENV_NAMES {
        script.push_str(&format!(
            "\nbuiltin printf 'ENVPILOT_LOGIN_ENV:{variable}=%s\\n' \"${{{variable}-}}\""
        ));
    }

    let mut child = match std::process::Command::new(&shell)
        .args(["-lic", script.as_str()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return LoginShell::default(),
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return LoginShell::default();
    };

    let deadline = Instant::now() + LOGIN_PATH_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return LoginShell::default();
            }
        }
    }

    let mut output = String::new();
    if BufReader::new(stdout).read_to_string(&mut output).is_err() {
        return LoginShell::default();
    }
    parse_login_output(&output)
}

fn parse_login_output(output: &str) -> LoginShell {
    // rc 可能先打印别的内容，取最后一条带标记的 PATH。
    let path = output
        .lines()
        .filter_map(|line| line.strip_prefix(LOGIN_PATH_MARKER))
        .next_back()
        .and_then(|value| {
            let dirs: Vec<PathBuf> = std::env::split_paths(value)
                .filter(|dir| !dir.as_os_str().is_empty())
                .collect();
            (!dirs.is_empty()).then_some(dirs)
        });

    let mut vars: Vec<(String, String)> = Vec::new();
    for line in output.lines() {
        let Some(rest) = line.strip_prefix(LOGIN_ENV_MARKER) else {
            continue;
        };
        let Some((name, value)) = rest.split_once('=') else {
            continue;
        };
        if value.is_empty() || !LOGIN_ENV_NAMES.contains(&name) {
            continue;
        }
        match vars.iter_mut().find(|(known, _)| known == name) {
            Some(entry) => entry.1 = value.to_string(),
            None => vars.push((name.to_string(), value.to_string())),
        }
    }

    LoginShell { path, vars }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 这些用例要真的跑 `/bin/echo`、`/bin/sleep`：只在 unix 上跑，
    // Windows 的执行路径靠 `which_candidates` / 注册表那些纯函数用例覆盖。
    #[cfg(unix)]
    #[test]
    fn runs_argv_without_a_shell() {
        let output = RealOs
            .run(&Command::new("/bin/echo", ["a b", "$HOME"]))
            .expect("echo 应该能跑");
        assert!(output.success());
        // 参数原样传出：没有变量展开，也没有按空格再切一次。
        assert_eq!(output.stdout, "a b $HOME\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_command_is_killed_and_has_no_exit_code() {
        let token = std::sync::Arc::new(AtomicBool::new(false));
        let canceller = token.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            canceller.store(true, Ordering::SeqCst);
        });

        let started = Instant::now();
        let output = RealOs
            .run_cancellable(&Command::new("/bin/sleep", ["5"]), &token)
            .expect("sleep 应该能启动");

        handle.join().unwrap();
        assert!(output.exit_code.is_none());
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn a_cancellable_command_returns_its_output_when_not_cancelled() {
        let output = RealOs
            .run_cancellable(
                &Command::new("/bin/echo", ["done"]),
                &AtomicBool::new(false),
            )
            .expect("echo 应该能跑");
        assert_eq!(output.exit_code, Some(0));
        assert_eq!(output.stdout, "done\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_watched_command_streams_its_output() {
        let mut chunks = String::new();
        let output = RealOs
            .run_cancellable_watched(
                &Command::new("/bin/echo", ["流式输出"]),
                &AtomicBool::new(false),
                None,
                &mut |chunk| chunks.push_str(chunk),
            )
            .expect("echo 应该能跑");

        assert_eq!(output.exit_code, Some(0));
        assert!(chunks.contains("流式输出"), "观察者应该收到输出：{chunks:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_outlives_its_timeout_is_killed_and_reported() {
        let started = Instant::now();
        let error = RealOs
            .run_cancellable_watched(
                &Command::new("/bin/sleep", ["30"]),
                &AtomicBool::new(false),
                Some(Duration::from_millis(300)),
                &mut |_| {},
            )
            .expect_err("超时的命令应该报错");

        match error {
            OsError::Timeout { program, seconds } => {
                assert_eq!(program, "/bin/sleep");
                assert_eq!(seconds, 0, "不足一秒的超时按 0 秒上报");
            }
            other => panic!("预期超时，实际 {other:?}"),
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "超时不该等到命令自己结束"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_finishes_within_its_timeout_is_unaffected() {
        let output = RealOs
            .run_cancellable_watched(
                &Command::new("/bin/echo", ["done"]),
                &AtomicBool::new(false),
                Some(Duration::from_secs(30)),
                &mut |_| {},
            )
            .expect("echo 应该能跑");

        assert_eq!(output.exit_code, Some(0));
        assert_eq!(output.stdout, "done\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_timeout_kills_the_direct_child_instead_of_waiting_for_it() {
        // 进程组清理与取消走同一个 kill_tree，由 cancelling_kills_the_whole_process_group 覆盖；
        // 这里只确认超时后直接子进程不会活到命令自己结束。
        let started = Instant::now();
        let result = RealOs.run_cancellable_watched(
            &Command::new("/bin/sleep", ["30"]),
            &AtomicBool::new(false),
            Some(Duration::from_millis(300)),
            &mut |_| {},
        );

        assert!(
            matches!(result, Err(OsError::Timeout { .. })),
            "预期超时，实际 {result:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "超时要杀掉子进程，不能等它跑完 30 秒"
        );
    }

    #[test]
    fn an_already_cancelled_command_never_spawns() {
        let output = RealOs
            .run_cancellable(&Command::new("/bin/echo", ["never"]), &AtomicBool::new(true))
            .expect("取消不该算错误");
        assert!(output.exit_code.is_none());
        assert!(output.stdout.is_empty());
    }

    #[test]
    fn which_follows_path_order() {
        // Windows 的 PATH 里一定有 cmd.exe；unix 上找一个到处都有的 shell。
        let name = if cfg!(windows) { "cmd" } else { "sh" };
        let found = RealOs.which(name);
        assert!(!found.is_empty(), "{name} 应该能在 PATH 里找到");
        assert!(found[0].is_absolute());
    }

    #[test]
    fn percent_vars_are_expanded_for_registry_paths() {
        let lookup = |name: &str| match name {
            "USERPROFILE" => Some(r"C:\Users\me".to_string()),
            _ => None,
        };
        assert_eq!(
            expand_percent_vars(r"%USERPROFILE%\bin;%UNKNOWN%\x", lookup),
            r"C:\Users\me\bin;%UNKNOWN%\x"
        );
        assert_eq!(expand_percent_vars("no vars", |_| None), "no vars");
        assert_eq!(
            expand_percent_vars("%unterminated", |_| None),
            "%unterminated"
        );
    }

    #[test]
    fn which_candidates_follow_pathext_on_windows() {
        // 非 Windows：就是目录加原名。
        assert_eq!(
            which_candidates(Path::new("/usr/bin"), "git", None),
            vec![PathBuf::from("/usr/bin/git")]
        );

        // Windows：按 PATHEXT 补后缀，并保留原名兜底。
        let candidates = which_candidates(
            Path::new("/opt/bin"),
            "git",
            Some(".COM;.EXE;.BAT;.CMD"),
        );
        let names: Vec<String> = candidates
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["git.com", "git.exe", "git.bat", "git.cmd", "git"]);

        // 已经带后缀就原样查，不再重复补。
        assert_eq!(
            which_candidates(Path::new("/opt/bin"), "git.exe", Some(".EXE")),
            vec![PathBuf::from("/opt/bin/git.exe")]
        );
    }

    #[test]
    fn output_decoding_falls_back_to_gbk() {
        assert_eq!(decode_output("ok".as_bytes()), "ok");

        let (gbk, _, _) = encoding_rs::GBK.encode("安装失败：路径含中文");
        assert_eq!(decode_output(&gbk), "安装失败：路径含中文");
    }

    #[test]
    fn which_skips_non_executables() {
        assert!(RealOs.which("这个命令不存在-envpilot").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn login_path_comes_first_and_duplicates_are_dropped() {
        let login = Some(vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/bin"),
        ]);
        let process = Some(OsString::from("/usr/bin:/bin:/opt/homebrew/bin"));

        let merged = merge_paths(login, process).expect("合并后的 PATH");
        let dirs: Vec<PathBuf> = std::env::split_paths(&merged).collect();

        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
            ]
        );
    }

    #[test]
    fn an_empty_path_gives_no_path() {
        assert!(merge_paths(None, None).is_none());
        assert!(merge_paths(Some(Vec::new()), Some(OsString::new())).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_link_follows_symlinks_and_falls_back_to_the_given_path() {
        let dir = std::env::temp_dir().join("envpilot-resolve-link");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real-dir/bin")).unwrap();
        let target = dir.join("real-dir/bin/tool");
        std::fs::write(&target, "").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let dir_link = dir.join("linked-dir");
        std::os::unix::fs::symlink(dir.join("real-dir"), &dir_link).unwrap();

        assert_eq!(
            RealOs.resolve_link(&link),
            std::fs::canonicalize(&target).unwrap()
        );
        // 父目录是链接、这条路径本身不是：原样返回，来源规则照样能匹配。
        assert_eq!(
            RealOs.resolve_link(&dir_link.join("bin/tool")),
            dir_link.join("bin/tool")
        );
        assert_eq!(RealOs.resolve_link(&dir.join("missing")), dir.join("missing"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn login_output_keeps_whitelisted_env_and_the_last_path() {
        let output = "rc 的普通输出\n\
ENVPILOT_LOGIN_PATH=/opt/homebrew/bin:/usr/bin\n\
ENVPILOT_LOGIN_ENV:HOMEBREW_API_DOMAIN=https://mirror.example/api\n\
ENVPILOT_LOGIN_ENV:http_proxy=\n\
ENVPILOT_LOGIN_ENV:HTTPS_PROXY=http://127.0.0.1:7897\n\
ENVPILOT_LOGIN_ENV:NOT_ALLOWED=leak\n\
ENVPILOT_LOGIN_PATH=/usr/bin\n";

        let shell = parse_login_output(output);

        assert_eq!(shell.path.unwrap(), vec![PathBuf::from("/usr/bin")]);
        assert_eq!(
            shell.vars,
            vec![
                (
                    "HOMEBREW_API_DOMAIN".to_string(),
                    "https://mirror.example/api".to_string()
                ),
                (
                    "HTTPS_PROXY".to_string(),
                    "http://127.0.0.1:7897".to_string()
                ),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn login_env_vars_are_applied_to_spawned_processes() {
        let env = LoginEnv {
            path: None,
            vars: vec![("ENVPILOT_TEST_VALUE".to_string(), "从登录 shell 来".to_string())],
        };
        let mut process = std::process::Command::new("/usr/bin/env");
        apply_env(&mut process, &env);

        let output = process.output().expect("env 应该能跑");
        assert!(String::from_utf8_lossy(&output.stdout).contains("ENVPILOT_TEST_VALUE=从登录 shell 来"));
    }

    #[cfg(unix)]
    fn process_alive(pid: i32) -> bool {
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_kills_the_whole_process_group() {
        use std::os::unix::process::CommandExt;

        let dir = std::env::temp_dir().join(format!("envpilot-kill-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pid_file = dir.join("child.pid");

        // 直接子进程只负责拉起 sleep 就退出：模拟 brew 被杀后留下的 curl。
        let mut child = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                &format!("sleep 30 & echo $! > {}", pid_file.display()),
            ])
            .process_group(0)
            .spawn()
            .expect("sh 应该能启动");

        let deadline = Instant::now() + Duration::from_secs(3);
        while !pid_file.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let grandchild: i32 = std::fs::read_to_string(&pid_file)
            .expect("孙进程应该写出 pid")
            .trim()
            .parse()
            .expect("pid 应该是数字");
        assert!(process_alive(grandchild));

        kill_tree(&mut child);

        let deadline = Instant::now() + Duration::from_secs(3);
        while process_alive(grandchild) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!process_alive(grandchild), "同一进程组的孙进程应该被一起杀掉");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
