//! argv-only 执行器。
//!
//! 顺序固定：先给**所有**步骤过 policy 准入，再逐条「写 journal → 跑命令」。
//! 任何一步失败都按 journal 逆序回滚，包括失败那一步。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use envpilot_journal::{Entry, Journal, JournalError, Undo};
use envpilot_os::{Command, CommandOutput, Os, OsError};
use envpilot_policy::{gate, Approval, PolicyError, RiskLevel};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    /// 给用户看的说明。
    pub summary: String,
    pub command: Command,
    pub risk: RiskLevel,
    pub approval: Approval,
    /// 影响范围，需确认时展示给用户。
    pub scope: String,
    /// 这一步的撤销动作；只读步骤可以为空，其他风险级必须给出。
    pub undo: Option<Undo>,
    /// 执行命令前写好的文件（验证用的草稿、临时输入）。
    pub files: Vec<PreparedFile>,
    /// 这条命令需要管理员权限：Windows 上走提权助手（UAC 弹一次），
    /// 别的平台由 manifest 自己用 `pkexec` 表达，这里为 false。
    pub elevated: bool,
    /// 只读验证的重试策略；服务刚启动时可能还没开始监听，命令失败后按它重试。
    /// 只对 `risk == ReadOnly` 的步骤生效，写操作永远只跑一次。
    pub retry: Option<Retry>,
}

/// 只读验证的重试策略：有限次、固定间隔，重试不改变验证标准。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// 总共尝试次数（含第一次）。
    pub attempts: usize,
    pub delay: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedFile {
    pub path: PathBuf,
    pub contents: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rollback {
    pub step: String,
    pub result: Result<(), String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Succeeded,
    /// 有计划外的步骤需要先确认；此时一条命令都没跑。
    NeedsConfirmation {
        step: String,
        level: RiskLevel,
        scope: String,
    },
    /// 命令失败或登记失败；`rollback` 是按逆序执行的撤销结果。
    Failed {
        step: String,
        reason: String,
        rollback: Vec<Rollback>,
    },
    /// 用户取消；`step` 是取消时正在执行的那一步，步骤之间取消时为 `None`。
    /// `rollback` 与失败一样按 journal 逆序执行。
    Cancelled {
        step: Option<String>,
        rollback: Vec<Rollback>,
    },
}

/// 执行过程中的进度事件，只用于展示；结果以 [`RunOutcome`] 为准。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEvent {
    StepStarted {
        index: usize,
        total: usize,
        id: String,
        summary: String,
    },
    StepFinished {
        index: usize,
        total: usize,
        id: String,
        ok: bool,
    },
    /// 正在执行的命令新产生的一行输出（已去掉控制字符），只用于展示。
    StepOutput {
        output: String,
    },
    /// 开始按 journal 逆序回滚；`steps` 是待撤销的 journal 条目数。
    RollingBack {
        steps: usize,
    },
}

/// 单步命令的墙钟上限：超过就杀掉进程组并判失败，按 journal 逆序回滚。
/// 慢下载不会无限等下去；用户随时可以先取消。
pub const STEP_TIMEOUT: Duration = Duration::from_secs(600);

/// 单步在手边保留的输出量：只够取出最后一行展示，不把整段日志留在内存里。
const OUTPUT_BUFFER: usize = 8192;
const OUTPUT_TAIL: usize = 4096;

#[derive(Debug, Error)]
pub enum UndoError {
    #[error(transparent)]
    Os(#[from] OsError),
    #[error("撤销命令退出码 {exit_code:?}：{command}")]
    CommandFailed {
        command: String,
        exit_code: Option<i32>,
    },
}

pub struct Executor<'a, O: Os> {
    os: &'a O,
}

impl<'a, O: Os> Executor<'a, O> {
    pub fn new(os: &'a O) -> Self {
        Self { os }
    }

    pub fn run(&self, steps: &[Step], journal: &mut Journal) -> RunOutcome {
        self.run_with(steps, journal, &AtomicBool::new(false), &mut |_| {})
    }

    /// 与 [`Executor::run`] 相同，但每一步都检查取消令牌，并把进度事件交给 `observe`。
    /// 取消发生在步骤之间或命令执行期间；取消和失败一样按 journal 逆序回滚。
    pub fn run_with(
        &self,
        steps: &[Step],
        journal: &mut Journal,
        cancel: &AtomicBool,
        observe: &mut impl FnMut(RunEvent),
    ) -> RunOutcome {
        for step in steps {
            if let Err(PolicyError::NeedsConfirmation { level, scope }) =
                gate(step.risk, step.approval, &step.scope)
            {
                return RunOutcome::NeedsConfirmation {
                    step: step.id.clone(),
                    level,
                    scope,
                };
            }
        }

        let total = steps.len();
        for (index, step) in steps.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return self.cancelled(None, journal, observe);
            }
            observe(RunEvent::StepStarted {
                index,
                total,
                id: step.id.clone(),
                summary: step.summary.clone(),
            });

            for (file_index, file) in step.files.iter().enumerate() {
                let previous = self.os.read_file(&file.path).ok();
                if let Err(error) = journal.record(Entry {
                    step: format!("{}-file-{file_index}", step.id),
                    summary: format!("准备文件 {}", file.path.display()),
                    undo: Undo::RestoreFile {
                        path: file.path.clone(),
                        previous,
                    },
                }) {
                    return self.failed(
                        step,
                        index,
                        total,
                        JournalError::to_string(&error),
                        journal,
                        observe,
                    );
                }
                if let Err(error) = self.os.write_file(&file.path, &file.contents) {
                    return self.failed(step, index, total, error.to_string(), journal, observe);
                }
            }

            if step.risk != RiskLevel::ReadOnly {
                let Some(undo) = step.undo.clone() else {
                    return self.failed(
                        step,
                        index,
                        total,
                        "非只读步骤必须带撤销动作".into(),
                        journal,
                        observe,
                    );
                };
                let entry = Entry {
                    step: step.id.clone(),
                    summary: step.summary.clone(),
                    undo,
                };
                if let Err(error) = journal.record(entry) {
                    return self.failed(
                        step,
                        index,
                        total,
                        JournalError::to_string(&error),
                        journal,
                        observe,
                    );
                }
            }

            // 服务刚启动时端口可能还没就绪：只读验证失败后按策略重试。
            // 写操作永远只跑一次，避免把已经部分生效的副作用重复执行；提权命令同样只跑一次。
            let retry = step
                .retry
                .filter(|_| step.risk == RiskLevel::ReadOnly && !step.elevated);
            let attempts = retry.map_or(1, |policy| policy.attempts.max(1));
            let mut attempt = 1;

            let result = loop {
                let mut pending = String::new();
                let mut last = String::new();
                let result = {
                    let mut watch = |chunk: &str| {
                        pending.push_str(chunk);
                        let (lines, rest) = take_complete_lines(&pending);
                        pending = rest;
                        for raw in lines {
                            let Some(line) = display_line(&raw) else {
                                continue;
                            };
                            // 进度条靠 \r 反复重画同一行：内容没变就不重复上报。
                            if line == last {
                                continue;
                            }
                            last = line.clone();
                            observe(RunEvent::StepOutput { output: line });
                        }
                        // 一直没有换行的超长输出不能无限攒在内存里。
                        if pending.len() > OUTPUT_BUFFER {
                            let mut start = pending.len() - OUTPUT_TAIL;
                            while !pending.is_char_boundary(start) {
                                start -= 1;
                            }
                            pending.drain(..start);
                        }
                    };
                    if step.elevated {
                        // 提权助手跑完一次性写回输出：没有流式进度，超时同样按失败处理。
                        self.os.run_elevated(&step.command, Some(STEP_TIMEOUT))
                    } else {
                        self.os.run_cancellable_watched(
                            &step.command,
                            cancel,
                            Some(STEP_TIMEOUT),
                            &mut watch,
                        )
                    }
                };
                // 命令结束后把最后一段没有换行的输出也交出去。
                if let Some(line) = display_line(&pending) {
                    if line != last {
                        observe(RunEvent::StepOutput { output: line });
                    }
                }

                // 只重试「命令跑完但退出码非 0」：连接被拒属于这一类；
                // 超时、命令起不来等错误不重试，避免把 10 分钟的上限放大 20 倍。
                let failed = matches!(&result, Ok(output) if !output.success());
                let Some(policy) = retry.filter(|_| failed && attempt < attempts) else {
                    break result;
                };
                if cancel.load(Ordering::SeqCst) {
                    break result;
                }
                attempt += 1;
                observe(RunEvent::StepOutput {
                    output: format!(
                        "验证没通过，{} 毫秒后重试（第 {attempt}/{attempts} 次）",
                        policy.delay.as_millis()
                    ),
                });
                std::thread::sleep(policy.delay);
            };
            match result {
                Ok(output) if output.success() => {
                    if cancel.load(Ordering::SeqCst) {
                        return self.cancelled_during(step, index, total, journal, observe);
                    }
                    observe(RunEvent::StepFinished {
                        index,
                        total,
                        id: step.id.clone(),
                        ok: true,
                    });
                }
                Ok(output) => {
                    if cancel.load(Ordering::SeqCst) {
                        return self.cancelled_during(step, index, total, journal, observe);
                    }
                    return self.failed(
                        step,
                        index,
                        total,
                        exit_reason(&output),
                        journal,
                        observe,
                    );
                }
                Err(error) => {
                    if cancel.load(Ordering::SeqCst) {
                        return self.cancelled_during(step, index, total, journal, observe);
                    }
                    return self.failed(step, index, total, error.to_string(), journal, observe);
                }
            }
        }

        RunOutcome::Succeeded
    }

    /// 按 journal 逆序执行撤销。
    pub fn rollback(&self, journal: &Journal) -> Vec<Rollback> {
        journal
            .rollback_order()
            .map(|entry| Rollback {
                step: entry.step.clone(),
                result: self.undo(&entry.undo).map_err(|error| error.to_string()),
            })
            .collect()
    }

    fn failed(
        &self,
        step: &Step,
        index: usize,
        total: usize,
        reason: String,
        journal: &Journal,
        observe: &mut impl FnMut(RunEvent),
    ) -> RunOutcome {
        observe(RunEvent::StepFinished {
            index,
            total,
            id: step.id.clone(),
            ok: false,
        });
        RunOutcome::Failed {
            step: step.id.clone(),
            reason,
            rollback: self.rollback_reporting(journal, observe),
        }
    }

    fn cancelled_during(
        &self,
        step: &Step,
        index: usize,
        total: usize,
        journal: &Journal,
        observe: &mut impl FnMut(RunEvent),
    ) -> RunOutcome {
        observe(RunEvent::StepFinished {
            index,
            total,
            id: step.id.clone(),
            ok: false,
        });
        self.cancelled(Some(step.id.clone()), journal, observe)
    }

    fn cancelled(
        &self,
        step: Option<String>,
        journal: &Journal,
        observe: &mut impl FnMut(RunEvent),
    ) -> RunOutcome {
        RunOutcome::Cancelled {
            step,
            rollback: self.rollback_reporting(journal, observe),
        }
    }

    /// 先广播「开始回滚」，再按 journal 逆序执行撤销。
    fn rollback_reporting(
        &self,
        journal: &Journal,
        observe: &mut impl FnMut(RunEvent),
    ) -> Vec<Rollback> {
        if !journal.is_empty() {
            observe(RunEvent::RollingBack {
                steps: journal.len(),
            });
        }
        self.rollback(journal)
    }

    fn undo(&self, undo: &Undo) -> Result<(), UndoError> {
        match undo {
            Undo::RestoreFile { path, previous } => match previous {
                Some(contents) => self.os.write_file(path, contents)?,
                None => self.os.remove_file(path)?,
            },
            Undo::Run { command } => {
                let output = self.os.run(command)?;
                if !output.success() {
                    return Err(UndoError::CommandFailed {
                        command: command_line(command),
                        exit_code: output.exit_code,
                    });
                }
            }
            Undo::RunElevated { command } => {
                let output = self.os.run_elevated(command, Some(STEP_TIMEOUT))?;
                if !output.success() {
                    return Err(UndoError::CommandFailed {
                        command: command_line(command),
                        exit_code: output.exit_code,
                    });
                }
            }
        }
        Ok(())
    }
}

/// 把缓冲区拆成「已经完整的行」和「还没遇到换行的尾巴」。
///
/// `\r` 也算行结束：下载进度靠它反复重画同一行。
fn take_complete_lines(buffer: &str) -> (Vec<String>, String) {
    let mut lines = Vec::new();
    let mut rest = buffer;
    while let Some(pos) = rest.find(['\n', '\r']) {
        lines.push(rest[..pos].to_string());
        rest = &rest[pos + 1..];
    }
    (lines, rest.to_string())
}

/// 把一行原始输出整理成可展示的内容：去掉 ANSI 序列与控制字符，限制长度。
fn display_line(raw: &str) -> Option<String> {
    let line = strip_control(raw);
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut shown: String = line.chars().take(160).collect();
    if line.chars().count() > 160 {
        shown.push('…');
    }
    Some(shown)
}

fn strip_control(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            // ANSI CSI：ESC [ 之后一直跳到终止字节；其它 ESC 序列丢掉两个字符。
            if chars.peek() == Some(&'[') {
                chars.next();
                for code in chars.by_ref() {
                    if ('@'..='~').contains(&code) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
        } else if ch.is_control() {
            continue;
        } else {
            out.push(ch);
        }
    }
    out
}

fn exit_reason(output: &CommandOutput) -> String {
    match output.exit_code {
        Some(code) => format!("命令退出码 {code}"),
        None => "命令被信号终止".to_string(),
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
    use std::path::PathBuf;

    use envpilot_os::fake::FakeOs;

    use super::*;

    fn output(exit_code: i32, stdout: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(exit_code),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    fn step(id: &str, command: Command, risk: RiskLevel, undo: Undo) -> Step {
        Step {
            id: id.to_string(),
            summary: format!("{id} 的说明"),
            command,
            risk,
            approval: Approval::None,
            scope: id.to_string(),
            undo: Some(undo),
            files: Vec::new(),
            elevated: false,
            retry: None,
        }
    }

    fn uninstall(formula: &str) -> Undo {
        Undo::Run {
            command: Command::new("brew", ["uninstall", formula]),
        }
    }

    #[test]
    fn runs_steps_in_order_and_journals_each_before_execution() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["--prefix"]), output(0, "/opt/homebrew\n"))
            .on(
                Command::new("brew", ["install", "git"]),
                output(0, "installed\n"),
            );
        let steps = vec![
            step(
                "read-prefix",
                Command::new("brew", ["--prefix"]),
                RiskLevel::ReadOnly,
                uninstall("git"),
            ),
            step(
                "install-git",
                Command::new("brew", ["install", "git"]),
                RiskLevel::UserWrite,
                uninstall("git"),
            ),
        ];
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&steps, &mut journal);

        assert_eq!(outcome, RunOutcome::Succeeded);
        assert_eq!(
            os.calls(),
            vec![
                Command::new("brew", ["--prefix"]),
                Command::new("brew", ["install", "git"]),
            ]
        );
        let ids: Vec<&str> = journal.entries().iter().map(|entry| entry.step.as_str()).collect();
        assert_eq!(ids, ["install-git"]);
    }

    #[test]
    fn prepared_files_are_journalled_and_removed_on_rollback() {
        let os = FakeOs::new();
        os.on(
            Command::new("/opt/homebrew/bin/mysql", ["--execute", "SELECT 1"]),
            output(1, ""),
        );
        let mut verify = step(
            "verify-select-one",
            Command::new("/opt/homebrew/bin/mysql", ["--execute", "SELECT 1"]),
            RiskLevel::ReadOnly,
            Undo::RestoreFile {
                path: PathBuf::from("/tmp/envpilot/check.sql"),
                previous: None,
            },
        );
        verify.files = vec![PreparedFile {
            path: PathBuf::from("/tmp/envpilot/check.sql"),
            contents: "SELECT 1;".into(),
        }];
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&[verify], &mut journal);

        match outcome {
            RunOutcome::Failed { rollback, .. } => {
                assert_eq!(rollback.len(), 1);
                assert_eq!(rollback[0].step, "verify-select-one-file-0");
                assert!(rollback[0].result.is_ok());
            }
            other => panic!("预期失败，实际 {other:?}"),
        }
        assert!(os
            .read_file(std::path::Path::new("/tmp/envpilot/check.sql"))
            .is_err());
    }

    #[test]
    fn a_read_only_verify_retries_until_the_service_answers() {
        let os = FakeOs::new();
        let ping = Command::new("/opt/homebrew/bin/redis-cli", ["ping"]);
        // 服务刚启动：前两次还连不上，第三次才 PONG。
        os.on_sequence(
            ping.clone(),
            [output(1, ""), output(1, ""), output(0, "PONG\n")],
        );
        let mut verify = step(
            "verify-ping",
            ping.clone(),
            RiskLevel::ReadOnly,
            Undo::Run {
                command: Command::new("brew", ["uninstall", "redis"]),
            },
        );
        verify.undo = None;
        verify.retry = Some(Retry {
            attempts: 5,
            delay: std::time::Duration::ZERO,
        });
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(
            &[verify],
            &mut journal,
            &AtomicBool::new(false),
            &mut |event| events.push(event),
        );

        assert_eq!(outcome, RunOutcome::Succeeded);
        assert_eq!(os.calls(), vec![ping.clone(), ping.clone(), ping]);
        assert!(journal.is_empty());
        assert!(events.iter().any(|event| matches!(
            event,
            RunEvent::StepOutput { output } if output.contains("重试")
        )));
    }

    #[test]
    fn a_write_step_is_never_retried_even_with_a_policy() {
        let os = FakeOs::new();
        let install = Command::new("brew", ["install", "redis"]);
        os.on(install.clone(), output(1, "failed\n"));
        let mut write = step(
            "install-redis",
            install.clone(),
            RiskLevel::UserWrite,
            uninstall("redis"),
        );
        write.retry = Some(Retry {
            attempts: 5,
            delay: std::time::Duration::ZERO,
        });
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&[write], &mut journal);

        assert!(matches!(outcome, RunOutcome::Failed { .. }));
        // 只跑一次安装命令；回滚另算，不算重试。
        assert_eq!(os.calls().iter().filter(|call| **call == install).count(), 1);
    }

    #[test]
    fn an_unconfirmed_system_step_stops_before_running_anything() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["--prefix"]), output(0, "/opt/homebrew\n"));
        let steps = vec![
            step(
                "read-prefix",
                Command::new("brew", ["--prefix"]),
                RiskLevel::ReadOnly,
                uninstall("git"),
            ),
            step(
                "edit-paths",
                Command::new("lab", ["edit", "/etc/paths.d/envpilot"]),
                RiskLevel::SystemWrite,
                Undo::RestoreFile {
                    path: PathBuf::from("/etc/paths.d/envpilot"),
                    previous: None,
                },
            ),
        ];
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&steps, &mut journal);

        assert_eq!(
            outcome,
            RunOutcome::NeedsConfirmation {
                step: "edit-paths".into(),
                level: RiskLevel::SystemWrite,
                scope: "edit-paths".into(),
            }
        );
        assert!(os.calls().is_empty());
        assert!(journal.is_empty());
    }

    #[test]
    fn a_failure_rolls_back_in_reverse_order_including_the_failing_step() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["--prefix"]), output(0, "/opt/homebrew\n"))
            .on(
                Command::new("brew", ["install", "git"]),
                output(0, "installed\n"),
            )
            .on(Command::new("brew", ["install", "redis"]), output(1, ""))
            .on(Command::new("brew", ["uninstall", "git"]), output(0, ""));
        let steps = vec![
            step(
                "install-git",
                Command::new("brew", ["install", "git"]),
                RiskLevel::UserWrite,
                uninstall("git"),
            ),
            step(
                "install-redis",
                Command::new("brew", ["install", "redis"]),
                RiskLevel::UserWrite,
                Undo::RestoreFile {
                    path: PathBuf::from("/opt/homebrew/etc/redis.conf"),
                    previous: Some("original".into()),
                },
            ),
        ];
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&steps, &mut journal);

        match outcome {
            RunOutcome::Failed {
                step,
                reason,
                rollback,
            } => {
                assert_eq!(step, "install-redis");
                assert_eq!(reason, "命令退出码 1");
                let rollback_steps: Vec<&str> =
                    rollback.iter().map(|item| item.step.as_str()).collect();
                assert_eq!(rollback_steps, ["install-redis", "install-git"]);
                assert!(rollback.iter().all(|item| item.result.is_ok()));
            }
            other => panic!("预期失败，实际 {other:?}"),
        }
        // 失败后先回滚失败的步骤，再回滚已成功的步骤。
        assert_eq!(
            os.calls().last(),
            Some(&Command::new("brew", ["uninstall", "git"]))
        );
    }

    #[test]
    fn progress_events_follow_the_steps() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["--prefix"]), output(0, "/opt/homebrew\n"))
            .on(Command::new("brew", ["--version"]), output(0, "Homebrew 7.0.19\n"));
        let steps = vec![
            step(
                "read-prefix",
                Command::new("brew", ["--prefix"]),
                RiskLevel::ReadOnly,
                uninstall("git"),
            ),
            step(
                "read-version",
                Command::new("brew", ["--version"]),
                RiskLevel::ReadOnly,
                uninstall("git"),
            ),
        ];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(
            &steps,
            &mut journal,
            &AtomicBool::new(false),
            &mut |event| events.push(event),
        );

        assert_eq!(outcome, RunOutcome::Succeeded);
        assert_eq!(
            events,
            vec![
                RunEvent::StepStarted {
                    index: 0,
                    total: 2,
                    id: "read-prefix".into(),
                    summary: "read-prefix 的说明".into(),
                },
                RunEvent::StepFinished {
                    index: 0,
                    total: 2,
                    id: "read-prefix".into(),
                    ok: true,
                },
                RunEvent::StepStarted {
                    index: 1,
                    total: 2,
                    id: "read-version".into(),
                    summary: "read-version 的说明".into(),
                },
                RunEvent::StepFinished {
                    index: 1,
                    total: 2,
                    id: "read-version".into(),
                    ok: true,
                },
            ]
        );
    }

    #[test]
    fn output_during_a_step_is_reported_as_it_arrives() {
        let os = FakeOs::new();
        let command = Command::new("brew", ["install", "redis"]);
        os.on(command.clone(), output(0, ""))
            .streams(
                command.clone(),
                [
                    "==> Downloading redis\r",
                    "==> Downloading redis 42%\r",
                    "\u{1b}[32m==> Pouring redis\u{1b}[0m\n",
                ],
            );
        let steps = vec![step(
            "install-redis",
            command,
            RiskLevel::UserWrite,
            uninstall("redis"),
        )];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(
            &steps,
            &mut journal,
            &AtomicBool::new(false),
            &mut |event| events.push(event),
        );

        assert_eq!(outcome, RunOutcome::Succeeded);
        let outputs: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                RunEvent::StepOutput { output } => Some(output.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            outputs,
            [
                "==> Downloading redis",
                "==> Downloading redis 42%",
                "==> Pouring redis",
            ]
        );
    }

    #[test]
    fn every_new_line_is_reported_not_just_the_last_one() {
        let os = FakeOs::new();
        let command = Command::new("brew", ["install", "redis"]);
        os.on(command.clone(), output(0, "")).streams(
            command.clone(),
            [
                "==> Downloading openssl@4\n",
                "==> Downloading redis\n",
                "==> Pouring redis\n",
            ],
        );
        let steps = vec![step(
            "install-redis",
            command,
            RiskLevel::UserWrite,
            uninstall("redis"),
        )];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(
            &steps,
            &mut journal,
            &AtomicBool::new(false),
            &mut |event| events.push(event),
        );

        assert_eq!(outcome, RunOutcome::Succeeded);
        let outputs: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                RunEvent::StepOutput { output } => Some(output.as_str()),
                _ => None,
            })
            .collect();
        // 之前的实现只报最后一行，前两条会被吞掉。
        assert_eq!(
            outputs,
            [
                "==> Downloading openssl@4",
                "==> Downloading redis",
                "==> Pouring redis",
            ]
        );
    }

    #[test]
    fn a_line_split_across_chunks_is_reported_once_it_is_complete() {
        let os = FakeOs::new();
        let command = Command::new("brew", ["install", "redis"]);
        os.on(command.clone(), output(0, ""))
            .streams(command.clone(), ["==> Down", "loading redis\n"]);
        let steps = vec![step(
            "install-redis",
            command,
            RiskLevel::UserWrite,
            uninstall("redis"),
        )];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        Executor::new(&os).run_with(&steps, &mut journal, &AtomicBool::new(false), &mut {
            |event| events.push(event)
        });

        let outputs: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                RunEvent::StepOutput { output } => Some(output.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(outputs, ["==> Downloading redis"]);
    }

    #[test]
    fn output_without_a_trailing_newline_is_still_reported() {
        let os = FakeOs::new();
        let command = Command::new("brew", ["install", "redis"]);
        os.on(command.clone(), output(0, ""))
            .streams(command.clone(), ["==> Pouring redis"]);
        let steps = vec![step(
            "install-redis",
            command,
            RiskLevel::UserWrite,
            uninstall("redis"),
        )];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        Executor::new(&os).run_with(&steps, &mut journal, &AtomicBool::new(false), &mut {
            |event| events.push(event)
        });

        let outputs: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                RunEvent::StepOutput { output } => Some(output.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(outputs, ["==> Pouring redis"]);
    }

    #[test]
    fn a_timeout_fails_the_step_and_rolls_back_in_reverse_order() {
        let os = FakeOs::new();
        let install = Command::new("brew", ["install", "git"]);
        os.on(install.clone(), output(0, ""))
            .on(Command::new("brew", ["uninstall", "git"]), output(0, ""))
            .on(Command::new("brew", ["uninstall", "redis"]), output(0, ""))
            .times_out(Command::new("brew", ["install", "redis"]), 600);
        let steps = vec![
            step("install-git", install, RiskLevel::UserWrite, uninstall("git")),
            step(
                "install-redis",
                Command::new("brew", ["install", "redis"]),
                RiskLevel::UserWrite,
                uninstall("redis"),
            ),
        ];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(
            &steps,
            &mut journal,
            &AtomicBool::new(false),
            &mut |event| events.push(event),
        );

        match outcome {
            RunOutcome::Failed {
                step,
                reason,
                rollback,
            } => {
                assert_eq!(step, "install-redis");
                assert!(reason.contains("600"), "原因要带上超时秒数：{reason}");
                let steps: Vec<&str> =
                    rollback.iter().map(|item| item.step.as_str()).collect();
                assert_eq!(steps, ["install-redis", "install-git"]);
                assert!(rollback.iter().all(|item| item.result.is_ok()));
            }
            other => panic!("预期失败，实际 {other:?}"),
        }
    }

    #[test]
    fn cancelling_after_a_command_stops_before_the_next_step_and_rolls_back() {
        let token = std::sync::Arc::new(AtomicBool::new(false));
        let os = FakeOs::new();
        os.on(Command::new("brew", ["install", "git"]), output(0, ""))
            .on(Command::new("brew", ["uninstall", "git"]), output(0, ""))
            .cancels_after(Command::new("brew", ["install", "git"]), token.clone());
        let steps = vec![
            step(
                "install-git",
                Command::new("brew", ["install", "git"]),
                RiskLevel::UserWrite,
                uninstall("git"),
            ),
            step(
                "install-redis",
                Command::new("brew", ["install", "redis"]),
                RiskLevel::UserWrite,
                uninstall("redis"),
            ),
        ];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(&steps, &mut journal, &token, &mut |event| {
            events.push(event)
        });

        match outcome {
            RunOutcome::Cancelled { step, rollback } => {
                assert_eq!(step.as_deref(), Some("install-git"));
                assert_eq!(rollback.len(), 1);
                assert_eq!(rollback[0].step, "install-git");
                assert!(rollback[0].result.is_ok());
            }
            other => panic!("预期取消，实际 {other:?}"),
        }
        assert_eq!(
            os.calls(),
            vec![
                Command::new("brew", ["install", "git"]),
                Command::new("brew", ["uninstall", "git"]),
            ]
        );
        assert_eq!(
            events,
            vec![
                RunEvent::StepStarted {
                    index: 0,
                    total: 2,
                    id: "install-git".into(),
                    summary: "install-git 的说明".into(),
                },
                RunEvent::StepFinished {
                    index: 0,
                    total: 2,
                    id: "install-git".into(),
                    ok: false,
                },
                RunEvent::RollingBack { steps: 1 },
            ]
        );
    }

    #[test]
    fn cancelling_before_the_first_step_runs_nothing() {
        let os = FakeOs::new();
        let steps = vec![step(
            "install-git",
            Command::new("brew", ["install", "git"]),
            RiskLevel::UserWrite,
            uninstall("git"),
        )];
        let mut journal = Journal::new();
        let mut events = Vec::new();

        let outcome = Executor::new(&os).run_with(
            &steps,
            &mut journal,
            &AtomicBool::new(true),
            &mut |event| events.push(event),
        );

        assert_eq!(
            outcome,
            RunOutcome::Cancelled {
                step: None,
                rollback: Vec::new(),
            }
        );
        assert!(os.calls().is_empty());
        assert!(events.is_empty());
    }

    #[test]
    fn an_elevated_step_goes_through_the_helper_and_its_undo_does_too() {
        let os = FakeOs::new();
        let start = Command::new("sc", ["start", "MySQL80"]);
        let stop = Command::new("sc", ["stop", "MySQL80"]);
        // 起服务走提权助手；回滚也要提权，不能换成普通执行。
        os.on_elevated(start.clone(), output(1, "启动失败\n"))
            .on_elevated(stop.clone(), output(0, ""));
        let mut elevated = step(
            "start-service",
            start.clone(),
            RiskLevel::SystemWrite,
            Undo::RunElevated {
                command: stop.clone(),
            },
        );
        elevated.elevated = true;
        elevated.approval = Approval::Confirmed;
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&[elevated], &mut journal);

        match outcome {
            RunOutcome::Failed { step, rollback, .. } => {
                assert_eq!(step, "start-service");
                assert_eq!(rollback.len(), 1);
                assert!(rollback[0].result.is_ok());
            }
            other => panic!("预期失败并回滚，实际 {other:?}"),
        }
        assert_eq!(os.elevated_calls(), vec![start, stop]);
        // 一条普通执行都没发生：提权步骤不会悄悄降级成本用户执行。
        assert!(os.calls().is_empty());
    }

    #[test]
    fn a_declined_elevation_fails_the_step_with_a_readable_reason() {
        let os = FakeOs::new();
        let start = Command::new("sc", ["start", "MySQL80"]);
        // 没有登记提权输出：假适配器按「提权不可用」上报，等同于用户点了「否」。
        let mut elevated = step(
            "start-service",
            start,
            RiskLevel::SystemWrite,
            Undo::Run {
                command: Command::new("sc", ["stop", "MySQL80"]),
            },
        );
        elevated.elevated = true;
        elevated.approval = Approval::Confirmed;
        let mut journal = Journal::new();

        let outcome = Executor::new(&os).run(&[elevated], &mut journal);

        match outcome {
            RunOutcome::Failed { reason, .. } => {
                assert!(reason.contains("提权"), "原因要说清是提权的问题：{reason}")
            }
            other => panic!("预期失败，实际 {other:?}"),
        }
    }

    #[test]
    fn rollback_restores_or_deletes_files_from_the_journal() {
        let os = FakeOs::new();
        os.with_file("/opt/homebrew/etc/redis.conf", "brand new");
        let mut journal = Journal::new();
        journal
            .record(Entry {
                step: "edit-redis-conf".into(),
                summary: "改 redis.conf".into(),
                undo: Undo::RestoreFile {
                    path: PathBuf::from("/opt/homebrew/etc/redis.conf"),
                    previous: Some("original".into()),
                },
            })
            .unwrap();
        journal
            .record(Entry {
                step: "write-paths".into(),
                summary: "新建 paths 文件".into(),
                undo: Undo::RestoreFile {
                    path: PathBuf::from("/etc/paths.d/envpilot"),
                    previous: None,
                },
            })
            .unwrap();
        os.with_file("/etc/paths.d/envpilot", "/opt/homebrew/bin");

        let report = Executor::new(&os).rollback(&journal);

        assert!(report.iter().all(|item| item.result.is_ok()));
        assert!(
            os.read_file(std::path::Path::new("/opt/homebrew/etc/redis.conf"))
                .unwrap()
                == "original"
        );
        assert!(os
            .read_file(std::path::Path::new("/etc/paths.d/envpilot"))
            .is_err());
    }
}
