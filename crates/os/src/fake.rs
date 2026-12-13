use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use crate::{Command, CommandOutput, Os, OsError};

/// 回放用假适配器：按注册好的「命令 → 输出」应答，并记录所有调用。
///
/// 断言「先写 journal 再执行」「回滚按逆序」这类顺序时，靠 [`FakeOs::calls`]。
#[derive(Debug, Default)]
pub struct FakeOs {
    responses: RefCell<HashMap<Command, CommandOutput>>,
    /// 同一命令按调用顺序返回不同输出，用来回放「前几次失败、后来成功」。
    sequences: RefCell<HashMap<Command, VecDeque<CommandOutput>>>,
    calls: RefCell<Vec<Command>>,
    path_dirs: RefCell<Vec<PathBuf>>,
    executables: RefCell<BTreeSet<PathBuf>>,
    links: RefCell<BTreeMap<PathBuf, PathBuf>>,
    files: RefCell<BTreeMap<PathBuf, String>>,
    env: RefCell<BTreeMap<String, String>>,
    home: RefCell<Option<PathBuf>>,
    temp: RefCell<Option<PathBuf>>,
    /// 命令跑完后置位取消令牌，用来回放「执行中途点了取消」。
    cancels_after: RefCell<HashMap<Command, Arc<AtomicBool>>>,
    /// 命令运行期间依次交给观察者的输出块，用来回放进度里的实时日志。
    streams: RefCell<HashMap<Command, Vec<String>>>,
    /// 这些命令一跑就按超时上报，用来回放「慢下载被判失败并回滚」。
    timeouts: RefCell<HashMap<Command, u64>>,
    /// 「环境变了」的通知次数；Windows 上真实实现会广播 `WM_SETTINGCHANGE`。
    env_notices: Cell<usize>,
    /// 提权执行时预期的输出：只有登记过的命令才算「助手跑通了」。
    elevated: RefCell<HashMap<Command, CommandOutput>>,
    /// 走提权助手的命令，按调用顺序记下来，用来断言哪些步骤真的提权了。
    elevated_calls: RefCell<Vec<Command>>,
}

impl FakeOs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on(&self, command: Command, output: CommandOutput) -> &Self {
        self.responses.borrow_mut().insert(command, output);
        self
    }

    /// 同一条命令按顺序返回这些输出；队列用完后退回 [`FakeOs::on`] 注册的固定输出。
    pub fn on_sequence(
        &self,
        command: Command,
        outputs: impl IntoIterator<Item = CommandOutput>,
    ) -> &Self {
        self.sequences
            .borrow_mut()
            .insert(command, outputs.into_iter().collect());
        self
    }

    pub fn with_path_dirs(
        &self,
        dirs: impl IntoIterator<Item = impl Into<PathBuf>>,
    ) -> &Self {
        self.path_dirs
            .borrow_mut()
            .extend(dirs.into_iter().map(Into::into));
        self
    }

    pub fn with_executable(&self, path: impl Into<PathBuf>) -> &Self {
        self.executables.borrow_mut().insert(path.into());
        self
    }

    /// 注册一条符号链接：`from` 这条路径本身指向 `to`。
    pub fn with_link(&self, from: impl Into<PathBuf>, to: impl Into<PathBuf>) -> &Self {
        self.links.borrow_mut().insert(from.into(), to.into());
        self
    }

    pub fn with_file(&self, path: impl Into<PathBuf>, contents: impl Into<String>) -> &Self {
        self.files.borrow_mut().insert(path.into(), contents.into());
        self
    }

    pub fn with_env(&self, name: impl Into<String>, value: impl Into<String>) -> &Self {
        self.env.borrow_mut().insert(name.into(), value.into());
        self
    }

    pub fn with_home(&self, path: impl Into<PathBuf>) -> &Self {
        *self.home.borrow_mut() = Some(path.into());
        self
    }

    pub fn with_temp(&self, path: impl Into<PathBuf>) -> &Self {
        *self.temp.borrow_mut() = Some(path.into());
        self
    }

    /// 这条命令跑完后把 `token` 置为 true，模拟用户在它执行期间点了取消。
    pub fn cancels_after(&self, command: Command, token: Arc<AtomicBool>) -> &Self {
        self.cancels_after.borrow_mut().insert(command, token);
        self
    }

    /// 这条命令运行期间依次回调这些输出块，模拟命令实时打印进度。
    pub fn streams(
        &self,
        command: Command,
        chunks: impl IntoIterator<Item = impl Into<String>>,
    ) -> &Self {
        self.streams
            .borrow_mut()
            .insert(command, chunks.into_iter().map(Into::into).collect());
        self
    }

    /// 这条命令一跑就按超时上报，模拟慢下载超过时限。
    pub fn times_out(&self, command: Command, seconds: u64) -> &Self {
        self.timeouts.borrow_mut().insert(command, seconds);
        self
    }

    /// 按调用顺序返回跑过的所有命令。
    pub fn calls(&self) -> Vec<Command> {
        self.calls.borrow().clone()
    }

    /// 收到过几次「环境变了、通知系统重读」。
    pub fn env_notices(&self) -> usize {
        self.env_notices.get()
    }

    /// 这条命令走提权助手时返回它；没登记就按「提权不可用」报错。
    pub fn on_elevated(&self, command: Command, output: CommandOutput) -> &Self {
        self.elevated.borrow_mut().insert(command, output);
        self
    }

    /// 按调用顺序返回走提权助手的命令。
    pub fn elevated_calls(&self) -> Vec<Command> {
        self.elevated_calls.borrow().clone()
    }
}

impl Os for FakeOs {
    fn run(&self, command: &Command) -> Result<CommandOutput, OsError> {
        command.validate()?;
        self.calls.borrow_mut().push(command.clone());
        let next = self
            .sequences
            .borrow_mut()
            .get_mut(command)
            .and_then(VecDeque::pop_front);
        let output = match next {
            Some(output) => output,
            None => self
                .responses
                .borrow()
                .get(command)
                .cloned()
                .ok_or_else(|| OsError::Unexpected(command_line(command)))?,
        };
        if let Some(token) = self.cancels_after.borrow().get(command) {
            token.store(true, Ordering::SeqCst);
        }
        Ok(output)
    }

    fn run_cancellable_watched(
        &self,
        command: &Command,
        cancel: &AtomicBool,
        _timeout: Option<Duration>,
        observe: &mut dyn FnMut(&str),
    ) -> Result<CommandOutput, OsError> {
        if let Some(chunks) = self.streams.borrow().get(command) {
            for chunk in chunks {
                observe(chunk);
            }
        }
        if let Some(seconds) = self.timeouts.borrow().get(command) {
            self.calls.borrow_mut().push(command.clone());
            return Err(OsError::Timeout {
                program: command.program.clone(),
                seconds: *seconds,
            });
        }
        self.run_cancellable(command, cancel)
    }

    fn which(&self, name: &str) -> Vec<PathBuf> {
        if name.contains('/') {
            let path = PathBuf::from(name);
            return if self.is_executable(&path) {
                vec![path]
            } else {
                Vec::new()
            };
        }
        let executables = self.executables.borrow();
        let mut found: Vec<PathBuf> = Vec::new();
        for dir in self.path_dirs.borrow().iter() {
            let candidate = dir.join(name);
            if executables.contains(&candidate) && !found.contains(&candidate) {
                found.push(candidate);
            }
        }
        found
    }

    fn is_executable(&self, path: &Path) -> bool {
        self.executables.borrow().contains(path)
    }

    fn resolve_link(&self, path: &Path) -> PathBuf {
        let links = self.links.borrow();
        let mut current = path.to_path_buf();
        // 链式链接最多跟 16 跳，互相指向时不会死循环。
        for _ in 0..16 {
            match links.get(&current) {
                Some(target) => current = target.clone(),
                None => break,
            }
        }
        current
    }

    fn read_file(&self, path: &Path) -> Result<String, OsError> {
        self.files.borrow().get(path).cloned().ok_or_else(|| OsError::Read {
            path: path.display().to_string(),
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        })
    }

    fn write_file(&self, path: &Path, contents: &str) -> Result<(), OsError> {
        self.files
            .borrow_mut()
            .insert(path.to_path_buf(), contents.to_string());
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<(), OsError> {
        self.files.borrow_mut().remove(path);
        Ok(())
    }

    fn create_dir_all(&self, _path: &Path) -> Result<(), OsError> {
        Ok(())
    }

    fn env_var(&self, name: &str) -> Option<String> {
        self.env.borrow().get(name).cloned()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        self.home.borrow().clone()
    }

    fn temp_dir(&self) -> Result<PathBuf, OsError> {
        self.temp
            .borrow()
            .clone()
            .ok_or_else(|| OsError::InvalidCommand("假适配器没有设置临时目录".into()))
    }

    fn notify_env_changed(&self) {
        self.env_notices.set(self.env_notices.get() + 1);
    }

    fn run_elevated(
        &self,
        command: &Command,
        _timeout: Option<Duration>,
    ) -> Result<CommandOutput, OsError> {
        command.validate()?;
        self.elevated_calls.borrow_mut().push(command.clone());
        self.elevated
            .borrow()
            .get(command)
            .cloned()
            .ok_or_else(|| {
                OsError::ElevationUnavailable(format!(
                    "假适配器没有登记提权输出：{}",
                    command_line(command)
                ))
            })
    }
}

fn command_line(command: &Command) -> String {
    let mut line = command.program.clone();
    for arg in &command.args {
        line.push(' ');
        line.push_str(arg);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(stdout: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(0),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn replays_registered_output_and_records_calls() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["--prefix"]), output("/opt/homebrew\n"));

        let result = os.run(&Command::new("brew", ["--prefix"])).unwrap();

        assert_eq!(result.stdout, "/opt/homebrew\n");
        assert_eq!(os.calls(), vec![Command::new("brew", ["--prefix"])]);
    }

    #[test]
    fn unmatched_command_is_an_error() {
        let os = FakeOs::new();
        assert!(matches!(
            os.run(&Command::new("brew", ["install", "go"])),
            Err(OsError::Unexpected(_))
        ));
    }

    #[test]
    fn remove_file_deletes_registered_files_and_is_idempotent() {
        let os = FakeOs::new();
        os.with_file("/tmp/rc", "export PATH=/opt/homebrew/bin");
        os.remove_file(Path::new("/tmp/rc")).unwrap();
        assert!(os.read_file(Path::new("/tmp/rc")).is_err());
        os.remove_file(Path::new("/tmp/rc")).unwrap();
    }

    #[test]
    fn which_returns_every_hit_in_path_order() {
        let os = FakeOs::new();
        os.with_path_dirs(["/usr/bin", "/opt/homebrew/bin"])
            .with_executable("/opt/homebrew/bin/python3")
            .with_executable("/usr/bin/python3");

        assert_eq!(
            os.which("python3"),
            vec![
                PathBuf::from("/usr/bin/python3"),
                PathBuf::from("/opt/homebrew/bin/python3")
            ]
        );
    }

    #[test]
    fn resolve_link_follows_chains_and_stops_at_plain_paths() {
        let os = FakeOs::new();
        os.with_link("/usr/local/bin/mvn", "/opt/homebrew/bin/mvn")
            .with_link("/opt/homebrew/bin/mvn", "/Applications/IDEA/maven3/bin/mvn");

        assert_eq!(
            os.resolve_link(Path::new("/usr/local/bin/mvn")),
            PathBuf::from("/Applications/IDEA/maven3/bin/mvn")
        );
        assert_eq!(
            os.resolve_link(Path::new("/usr/bin/git")),
            PathBuf::from("/usr/bin/git")
        );
    }

    #[test]
    fn resolve_link_gives_up_on_a_cycle() {
        let os = FakeOs::new();
        os.with_link("/a", "/b").with_link("/b", "/a");

        let resolved = os.resolve_link(Path::new("/a"));
        assert!(resolved == Path::new("/a") || resolved == Path::new("/b"), "{resolved:?}");
    }
}
