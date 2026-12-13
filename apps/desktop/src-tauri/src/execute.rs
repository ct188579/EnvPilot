//! 执行接线：计划 → 逐条审批 → argv-only 执行器 → journal 逆序回滚。
//!
//! 前端只传 manifest 标识和「已经看过影响范围并确认」的步骤；命令、版本、
//! URL、哈希全部由 planner 从仓库展开。审批按「步骤 id + 影响范围」绑定，
//! 重新生成的计划对不上就不算确认，一条命令都不会跑。

use std::sync::atomic::AtomicBool;

use envpilot_diagnose::Playbooks;
use envpilot_executor::{Executor, Rollback, RunEvent, RunOutcome, Step};
use envpilot_journal::Journal;
use envpilot_knowledge::Registry;
use envpilot_os::Os;
use envpilot_planner::{plan, Goal, Plan, PlanContext};
use envpilot_policy::{Approval, RiskLevel};
use envpilot_snapshot::Snapshot;
use serde::{Deserialize, Serialize};

use crate::rescue::{view as plan_view, PlanView};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    #[default]
    Install,
    Uninstall,
    Repair,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecuteInput {
    #[serde(default)]
    pub action: Action,
    pub tool: String,
    #[serde(default)]
    pub version: Option<String>,
    /// 修复用的 playbook 标识；planner 会核对它是否适用于这个软件和当前症状。
    #[serde(default)]
    pub playbook: Option<String>,
    #[serde(default)]
    pub approvals: Vec<ApprovalInput>,
}

/// 用户对某一步的单独确认；`scope` 必须等于计划里这一步的影响范围。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovalInput {
    pub id: String,
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackView {
    pub step: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum OutcomeView {
    Succeeded,
    /// 有步骤没拿到确认；此时一条命令都没跑。
    NeedsConfirmation {
        step: String,
        risk: String,
        scope: String,
    },
    Failed {
        step: String,
        reason: String,
        rollback: Vec<RollbackView>,
    },
    /// 用户取消；回滚与失败一样按 journal 逆序执行。
    Cancelled {
        step: Option<String>,
        rollback: Vec<RollbackView>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionView {
    /// 这次真正执行的计划；快照变了就会和之前展示的不同。
    pub plan: PlanView,
    pub outcome: OutcomeView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProgressPhase {
    Running,
    RollingBack,
}

/// 进度里保留的输出行数：够看清命令在做什么，又不把整段日志塞进每个事件。
const OUTPUT_LINES: usize = 8;

/// 执行进度的前端视图；由执行器的 [`RunEvent`] 折叠而成。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressView {
    pub total: usize,
    pub completed: usize,
    /// 正在跑（或正在回滚）的那一步的说明。
    pub current: Option<String>,
    /// 当前命令最近几行输出，最新的在最后；只用于让用户看到命令还活着。
    pub output: Vec<String>,
    pub phase: ProgressPhase,
}

/// 把执行事件折叠成「已完成 / 共几步」；只在展示层使用。
#[derive(Debug, Default)]
pub struct Progress {
    total: usize,
    completed: usize,
    current: Option<String>,
    output: Vec<String>,
}

impl Progress {
    pub fn update(&mut self, event: &RunEvent) -> ProgressView {
        match event {
            RunEvent::StepStarted {
                index,
                total,
                summary,
                ..
            } => {
                self.total = *total;
                self.completed = *index;
                self.current = Some(summary.clone());
                self.output.clear();
            }
            RunEvent::StepFinished { index, total, .. } => {
                self.total = *total;
                self.completed = index + 1;
                self.current = None;
                self.output.clear();
            }
            RunEvent::StepOutput { output } => {
                self.output.push(output.clone());
                // 只留最近几行：进度条靠 \r 重画同一行时不会把窗口撑满。
                if self.output.len() > OUTPUT_LINES {
                    let overflow = self.output.len() - OUTPUT_LINES;
                    self.output.drain(..overflow);
                }
            }
            RunEvent::RollingBack { steps } => {
                self.current = Some(format!("正在回滚 {steps} 项改动"));
                self.output.clear();
            }
        }
        ProgressView {
            total: self.total,
            completed: self.completed,
            current: self.current.clone(),
            output: self.output.clone(),
            phase: match event {
                RunEvent::RollingBack { .. } => ProgressPhase::RollingBack,
                _ => ProgressPhase::Running,
            },
        }
    }
}

/// 前端选的目标 → planner 的目标。标识必须来自仓库，缺 playbook 的修复直接拒绝。
pub fn goal(
    action: Action,
    tool: &str,
    version: Option<&str>,
    playbook: Option<&str>,
) -> Result<Goal, String> {
    Ok(match action {
        Action::Install => Goal::Install {
            tool: tool.to_string(),
            version: version.map(str::to_string),
        },
        Action::Uninstall => Goal::Uninstall {
            tool: tool.to_string(),
        },
        Action::Repair => Goal::Repair {
            tool: tool.to_string(),
            playbook: playbook
                .ok_or_else(|| "修复要带上 playbook 标识".to_string())?
                .to_string(),
        },
    })
}

/// 按当前快照出计划，不执行任何命令；市场页的安装和卸载按钮走这里，不经过模型。
pub fn plan_goal(
    registry: &Registry,
    playbooks: &Playbooks,
    snapshot: &Snapshot,
    context: &PlanContext,
    goal: &Goal,
) -> Result<PlanView, String> {
    let plan = plan(goal, registry, playbooks, snapshot, context).map_err(|err| err.to_string())?;
    Ok(plan_view(&plan))
}

/// 按当前快照重新出计划再执行；计划出不来就不执行任何命令。
#[cfg(test)]
pub fn execute_goal<O: Os>(
    os: &O,
    registry: &Registry,
    playbooks: &Playbooks,
    snapshot: &Snapshot,
    context: &PlanContext,
    input: &ExecuteInput,
) -> Result<ExecutionView, String> {
    execute_goal_with(
        os,
        registry,
        playbooks,
        snapshot,
        context,
        input,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

/// 与 [`execute_goal`] 相同，但执行期间可以取消，并把进度事件交给 `observe`。
#[allow(clippy::too_many_arguments)]
pub fn execute_goal_with<O: Os>(
    os: &O,
    registry: &Registry,
    playbooks: &Playbooks,
    snapshot: &Snapshot,
    context: &PlanContext,
    input: &ExecuteInput,
    cancel: &AtomicBool,
    observe: &mut impl FnMut(RunEvent),
) -> Result<ExecutionView, String> {
    let goal = goal(
        input.action,
        &input.tool,
        input.version.as_deref(),
        input.playbook.as_deref(),
    )?;
    let plan =
        plan(&goal, registry, playbooks, snapshot, context).map_err(|err| err.to_string())?;
    Ok(run_plan_with(os, &plan, &input.approvals, cancel, observe))
}

#[cfg(test)]
pub fn run_plan<O: Os>(os: &O, plan: &Plan, approvals: &[ApprovalInput]) -> ExecutionView {
    run_plan_with(
        os,
        plan,
        approvals,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

pub fn run_plan_with<O: Os>(
    os: &O,
    plan: &Plan,
    approvals: &[ApprovalInput],
    cancel: &AtomicBool,
    observe: &mut impl FnMut(RunEvent),
) -> ExecutionView {
    let steps: Vec<Step> = plan
        .steps
        .iter()
        .map(|planned| {
            let mut step = planned.step.clone();
            if approvals
                .iter()
                .any(|approval| approval.id == step.id && approval.scope == step.scope)
            {
                step.approval = Approval::Confirmed;
            }
            step
        })
        .collect();

    let mut journal = Journal::new();
    let outcome = Executor::new(os).run_with(&steps, &mut journal, cancel, observe);

    // 改过环境（注册表 PATH、shell 配置）就通知系统重读一遍：Windows 上广播
    // WM_SETTINGCHANGE，别的平台是空实现。成功、失败回滚、取消回滚都走这里；
    // 停在「等确认」时一条命令都没跑，不用通知。
    let wrote = steps.iter().any(|step| step.risk != RiskLevel::ReadOnly);
    if wrote && !matches!(&outcome, RunOutcome::NeedsConfirmation { .. }) {
        os.notify_env_changed();
    }

    ExecutionView {
        plan: plan_view(plan),
        outcome: outcome_view(outcome),
    }
}

fn outcome_view(outcome: RunOutcome) -> OutcomeView {
    match outcome {
        RunOutcome::Succeeded => OutcomeView::Succeeded,
        RunOutcome::NeedsConfirmation { step, level, scope } => OutcomeView::NeedsConfirmation {
            step,
            risk: level.label().to_string(),
            scope,
        },
        RunOutcome::Failed {
            step,
            reason,
            rollback,
        } => OutcomeView::Failed {
            step,
            reason,
            rollback: rollback.into_iter().map(rollback_view).collect(),
        },
        RunOutcome::Cancelled { step, rollback } => OutcomeView::Cancelled {
            step,
            rollback: rollback.into_iter().map(rollback_view).collect(),
        },
    }
}

fn rollback_view(rollback: Rollback) -> RollbackView {
    RollbackView {
        step: rollback.step,
        ok: rollback.result.is_ok(),
        error: rollback.result.err(),
    }
}

#[cfg(test)]
mod tests {
    use envpilot_executor::PreparedFile;
    use envpilot_journal::Undo;
    use envpilot_knowledge::Category;
    use envpilot_os::{fake::FakeOs, Command, CommandOutput};
    use envpilot_planner::{Condition, Goal, PlannedStep, ShellRc};
    use envpilot_policy::RiskLevel;
    use envpilot_snapshot::{Health, SystemInfo, ToolSnapshot};

    use super::*;

    fn output(exit_code: i32, stdout: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(exit_code),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    fn registry() -> Registry {
        Registry::embedded().unwrap()
    }

    fn playbooks() -> Playbooks {
        Playbooks::embedded().unwrap()
    }

    fn snapshot_with(tools: Vec<ToolSnapshot>) -> Snapshot {
        Snapshot {
            system: SystemInfo {
                os: "macos".into(),
                os_version: None,
                arch: "aarch64".into(),
                cpu: None,
                gpu: None,
                memory_bytes: None,
                disk_total_bytes: None,
                disk_free_bytes: None,
                homebrew_prefix: Some("/opt/homebrew".into()),
            },
            tools,
        }
    }

    fn context() -> PlanContext {
        PlanContext {
            brew_prefix: Some("/opt/homebrew".into()),
            home: Some("/Users/student".into()),
            tmp: "/tmp/envpilot-verify".into(),
            installed_formulae: Vec::new(),
            running_services: Vec::new(),
            shell_rc: None,
            windows_path: None,
            available_programs: ["pkexec", "sudo", "apt-get", "dnf", "winget"]
                .map(str::to_string)
                .to_vec(),
        }
    }

    fn input(tool: &str, approvals: Vec<ApprovalInput>) -> ExecuteInput {
        ExecuteInput {
            action: Action::Install,
            tool: tool.to_string(),
            version: None,
            playbook: None,
            approvals,
        }
    }

    fn planned(step: Step) -> PlannedStep {
        PlannedStep {
            step,
            depends_on: Vec::new(),
            precondition: Condition::CommandSucceeds,
            postcondition: Condition::CommandSucceeds,
        }
    }

    fn step(id: &str, command: Command, risk: RiskLevel, undo: Undo) -> Step {
        Step {
            id: id.to_string(),
            summary: format!("{id} 的说明"),
            command,
            risk,
            approval: Approval::None,
            scope: format!("{id} 的影响范围"),
            undo: Some(undo),
            files: Vec::<PreparedFile>::new(),
            elevated: false,
            retry: None,
        }
    }

    fn uninstall(formula: &str) -> Undo {
        Undo::Run {
            command: Command::new("brew", ["uninstall", formula]),
        }
    }

    /// 一条系统态写步骤：没单独确认就不能执行。
    fn system_plan() -> Plan {
        Plan {
            goal: Goal::Install {
                tool: "mysql".into(),
                version: None,
            },
            steps: vec![planned(step(
                "start-service",
                Command::new("brew", ["services", "start", "mysql@9.7"]),
                RiskLevel::SystemWrite,
                uninstall("mysql@9.7"),
            ))],
        }
    }

    #[test]
    fn a_manifest_goal_runs_its_steps_in_order() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["install", "git"]), output(0, ""))
            .on(Command::new("brew", ["link", "git"]), output(0, ""))
            .on(
                Command::new(
                    "/opt/homebrew/bin/git",
                    ["init", "--quiet", "/tmp/envpilot-verify/repo"],
                ),
                output(0, ""),
            )
            .on(
                Command::new(
                    "/opt/homebrew/bin/git",
                    [
                        "-C",
                        "/tmp/envpilot-verify/repo",
                        "rev-parse",
                        "--is-inside-work-tree",
                    ],
                ),
                output(0, "true\n"),
            );

        let execution = execute_goal(
            &os,
            &registry(),
            &playbooks(),
            &snapshot_with(Vec::new()),
            &context(),
            &input("git", Vec::new()),
        )
        .unwrap();

        assert_eq!(execution.outcome, OutcomeView::Succeeded);
        assert_eq!(
            os.calls(),
            vec![
                Command::new("brew", ["install", "git"]),
                Command::new("brew", ["link", "git"]),
                Command::new(
                    "/opt/homebrew/bin/git",
                    ["init", "--quiet", "/tmp/envpilot-verify/repo"],
                ),
                Command::new(
                    "/opt/homebrew/bin/git",
                    [
                        "-C",
                        "/tmp/envpilot-verify/repo",
                        "rev-parse",
                        "--is-inside-work-tree",
                    ],
                ),
            ]
        );
        let ids: Vec<&str> = execution
            .plan
            .steps
            .iter()
            .map(|step| step.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "install-git",
                "link-git",
                "verify-init-repo",
                "verify-rev-parse"
            ]
        );
    }

    #[test]
    fn planning_a_goal_shows_the_steps_without_running_anything() {
        let view = plan_goal(
            &registry(),
            &playbooks(),
            &snapshot_with(Vec::new()),
            &context(),
            &goal(Action::Install, "git", None, None).unwrap(),
        )
        .unwrap();

        let ids: Vec<&str> = view.steps.iter().map(|step| step.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "install-git",
                "link-git",
                "verify-init-repo",
                "verify-rev-parse"
            ]
        );
        assert_eq!(view.goal.action, "install");
        assert_eq!(view.steps[0].program, "brew");
        assert_eq!(view.steps[0].args, ["install", "git"]);
        assert!(view.steps.iter().all(|step| !step.needs_confirmation));
    }

    #[test]
    fn a_chosen_version_must_exist_in_the_manifest() {
        let view = plan_goal(
            &registry(),
            &playbooks(),
            &snapshot_with(Vec::new()),
            &context(),
            &goal(Action::Install, "mysql", Some("9.7.4.1"), None).unwrap(),
        )
        .unwrap();
        assert_eq!(view.goal.version.as_deref(), Some("9.7.4.1"));
        assert_eq!(view.steps[0].args, ["install", "mysql@9.7"]);

        let err = plan_goal(
            &registry(),
            &playbooks(),
            &snapshot_with(Vec::new()),
            &context(),
            &goal(Action::Install, "mysql", Some("5.7"), None).unwrap(),
        )
        .unwrap_err();
        assert!(err.contains("没有版本 5.7"), "{err}");
    }

    #[test]
    fn an_uninstall_goal_stops_the_service_then_removes_the_formula() {
        let os = FakeOs::new();
        os.on(
            Command::new("brew", ["services", "stop", "mysql@9.7"]),
            output(0, ""),
        )
        .on(Command::new("brew", ["uninstall", "mysql@9.7"]), output(0, ""));
        let snapshot = snapshot_with(vec![ToolSnapshot {
            id: "mysql".into(),
            name: "MySQL".into(),
            name_en: "MySQL".into(),
            category: Category::Database,
            version: Some("9.7.4.1".into()),
            resolved_path: Some("/opt/homebrew/bin/mysql".into()),
            real_path: Some("/opt/homebrew/Cellar/mysql@9.7/9.7.4.1/bin/mysql".into()),
            manager: Some("Homebrew".into()),
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        }]);
        let mut ctx = context();
        ctx.installed_formulae = vec!["mysql@9.7".into()];
        ctx.running_services = vec!["mysql@9.7".into()];
        let uninstall = ExecuteInput {
            action: Action::Uninstall,
            tool: "mysql".into(),
            version: None,
            playbook: None,
            approvals: Vec::new(),
        };

        let view = plan_goal(
            &registry(),
            &playbooks(),
            &snapshot,
            &ctx,
            &goal(Action::Uninstall, "mysql", None, None).unwrap(),
        )
        .unwrap();
        assert_eq!(view.goal.action, "uninstall");
        assert_eq!(view.goal.version, None);
        let uninstall_step = &view.steps[1];
        assert_eq!(uninstall_step.risk, "破坏性");
        assert!(uninstall_step.needs_confirmation);

        // 破坏性步骤没单独确认：一条命令都不跑。
        let refused =
            execute_goal(&os, &registry(), &playbooks(), &snapshot, &ctx, &uninstall).unwrap();
        assert!(matches!(
            refused.outcome,
            OutcomeView::NeedsConfirmation { .. }
        ));
        assert!(os.calls().is_empty());

        let approved = execute_goal(
            &os,
            &registry(),
            &playbooks(),
            &snapshot,
            &ctx,
            &ExecuteInput {
                approvals: view
                    .steps
                    .iter()
                    .map(|step| ApprovalInput {
                        id: step.id.clone(),
                        scope: step.scope.clone(),
                    })
                    .collect(),
                ..uninstall
            },
        )
        .unwrap();
        assert_eq!(approved.outcome, OutcomeView::Succeeded);
        assert_eq!(
            os.calls(),
            vec![
                Command::new("brew", ["services", "stop", "mysql@9.7"]),
                Command::new("brew", ["uninstall", "mysql@9.7"]),
            ]
        );
    }

    #[test]
    fn an_installed_tool_is_refused_before_any_command() {
        let os = FakeOs::new();
        let installed = ToolSnapshot {
            id: "git".into(),
            name: "Git".into(),
            name_en: "Git".into(),
            category: Category::Tool,
            version: Some("2.39.5".into()),
            resolved_path: Some("/usr/bin/git".into()),
            real_path: Some("/usr/bin/git".into()),
            manager: None,
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        };

        let err = execute_goal(
            &os,
            &registry(),
            &playbooks(),
            &snapshot_with(vec![installed]),
            &context(),
            &input("git", Vec::new()),
        )
        .unwrap_err();

        assert!(err.contains("已经装好了"), "{err}");
        assert!(os.calls().is_empty());
    }

    #[test]
    fn an_unconfirmed_system_step_stops_before_any_command() {
        let os = FakeOs::new();

        let execution = run_plan(&os, &system_plan(), &[]);

        assert_eq!(
            execution.outcome,
            OutcomeView::NeedsConfirmation {
                step: "start-service".into(),
                risk: "系统态写".into(),
                scope: "start-service 的影响范围".into(),
            }
        );
        assert!(os.calls().is_empty());
    }

    #[test]
    fn approval_only_counts_for_the_scope_the_user_saw() {
        let os = FakeOs::new();
        os.on(
            Command::new("brew", ["services", "start", "mysql@9.7"]),
            output(0, ""),
        );

        let stale = run_plan(
            &os,
            &system_plan(),
            &[ApprovalInput {
                id: "start-service".into(),
                scope: "旧的影响范围".into(),
            }],
        );
        assert!(matches!(
            stale.outcome,
            OutcomeView::NeedsConfirmation { .. }
        ));
        assert!(os.calls().is_empty());

        let approved = run_plan(
            &os,
            &system_plan(),
            &[ApprovalInput {
                id: "start-service".into(),
                scope: "start-service 的影响范围".into(),
            }],
        );
        assert_eq!(approved.outcome, OutcomeView::Succeeded);
        assert_eq!(
            os.calls(),
            vec![Command::new("brew", ["services", "start", "mysql@9.7"])]
        );
    }

    #[test]
    fn a_failure_rolls_back_in_reverse_order() {
        let os = FakeOs::new();
        os.on(Command::new("brew", ["install", "git"]), output(0, ""))
            .on(Command::new("brew", ["install", "redis"]), output(1, ""))
            .on(Command::new("brew", ["uninstall", "redis"]), output(0, ""))
            .on(Command::new("brew", ["uninstall", "git"]), output(0, ""));
        let plan = Plan {
            goal: Goal::Install {
                tool: "redis".into(),
                version: None,
            },
            steps: vec![
                planned(step(
                    "install-git",
                    Command::new("brew", ["install", "git"]),
                    RiskLevel::UserWrite,
                    uninstall("git"),
                )),
                planned(step(
                    "install-redis",
                    Command::new("brew", ["install", "redis"]),
                    RiskLevel::UserWrite,
                    uninstall("redis"),
                )),
            ],
        };

        let execution = run_plan(&os, &plan, &[]);

        match execution.outcome {
            OutcomeView::Failed {
                step,
                reason,
                rollback,
            } => {
                assert_eq!(step, "install-redis");
                assert_eq!(reason, "命令退出码 1");
                let steps: Vec<&str> = rollback.iter().map(|item| item.step.as_str()).collect();
                assert_eq!(steps, ["install-redis", "install-git"]);
                assert!(rollback.iter().all(|item| item.ok));
            }
            other => panic!("预期失败，实际 {other:?}"),
        }
    }

    #[test]
    fn execution_view_serializes_camel_case() {
        let os = FakeOs::new();
        os.on(
            Command::new("brew", ["services", "start", "mysql@9.7"]),
            output(0, ""),
        );
        let execution = run_plan(
            &os,
            &system_plan(),
            &[ApprovalInput {
                id: "start-service".into(),
                scope: "start-service 的影响范围".into(),
            }],
        );

        let json = serde_json::to_value(&execution).unwrap();
        assert_eq!(json["outcome"]["status"], "succeeded");
        assert_eq!(json["plan"]["steps"][0]["needsConfirmation"], true);
        assert_eq!(json["plan"]["steps"][0]["program"], "brew");
    }

    fn off_path_mysql() -> ToolSnapshot {
        ToolSnapshot {
            id: "mysql".into(),
            name: "MySQL".into(),
            name_en: "MySQL".into(),
            category: Category::Database,
            version: Some("9.7.4".into()),
            resolved_path: Some("/usr/local/mysql/bin/mysql".into()),
            real_path: Some("/usr/local/mysql/bin/mysql".into()),
            manager: Some("MySQL 官方安装包".into()),
            on_path: false,
            health: Health::Warning,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        }
    }

    #[test]
    fn repairing_an_off_path_tool_appends_the_path_line_and_checks_it() {
        let line = "export PATH=\"/usr/local/mysql/bin:$PATH\"";
        let os = FakeOs::new();
        os.on(
            Command::new("grep", ["-Fxq", line, "/Users/student/.zshrc"]),
            output(0, ""),
        );
        let snapshot = snapshot_with(vec![off_path_mysql()]);
        let mut ctx = context();
        ctx.shell_rc = Some(ShellRc {
            path: "/Users/student/.zshrc".into(),
            contents: Some("export EDITOR=vim\n".into()),
        });

        let view = plan_goal(
            &registry(),
            &playbooks(),
            &snapshot,
            &ctx,
            &goal(Action::Repair, "mysql", None, Some("mysql-off-path")).unwrap(),
        )
        .unwrap();
        assert_eq!(view.goal.action, "repair");
        assert_eq!(view.goal.playbook.as_deref(), Some("mysql-off-path"));
        assert_eq!(view.steps.len(), 1);
        assert_eq!(view.steps[0].id, "path-mysql");
        assert_eq!(view.steps[0].risk, "用户态写");
        assert!(!view.steps[0].needs_confirmation);
        assert_eq!(view.steps[0].files, ["/Users/student/.zshrc"]);

        let execution = execute_goal(
            &os,
            &registry(),
            &playbooks(),
            &snapshot,
            &ctx,
            &ExecuteInput {
                action: Action::Repair,
                tool: "mysql".into(),
                version: None,
                playbook: Some("mysql-off-path".into()),
                approvals: Vec::new(),
            },
        )
        .unwrap();
        assert_eq!(execution.outcome, OutcomeView::Succeeded);
        assert_eq!(
            os.read_file(std::path::Path::new("/Users/student/.zshrc"))
                .unwrap(),
            format!("export EDITOR=vim\n{line}\n")
        );
        assert_eq!(
            os.calls(),
            vec![Command::new(
                "grep",
                ["-Fxq", line, "/Users/student/.zshrc"]
            )]
        );
        // 改完环境要通知系统重读：Windows 上这一步是广播 WM_SETTINGCHANGE。
        assert_eq!(os.env_notices(), 1);
    }

    #[test]
    fn stopping_for_confirmation_does_not_notify_the_system() {
        let os = FakeOs::new();
        let execution = run_plan(&os, &system_plan(), &[]);

        assert!(matches!(
            execution.outcome,
            OutcomeView::NeedsConfirmation { .. }
        ));
        assert!(os.calls().is_empty());
        assert_eq!(os.env_notices(), 0);
    }

    #[test]
    fn progress_folds_run_events_into_step_counts() {
        let mut progress = Progress::default();

        let started = progress.update(&RunEvent::StepStarted {
            index: 0,
            total: 2,
            id: "install-git".into(),
            summary: "安装 Git".into(),
        });
        assert_eq!(
            started,
            ProgressView {
                total: 2,
                completed: 0,
                current: Some("安装 Git".into()),
                output: Vec::new(),
                phase: ProgressPhase::Running,
            }
        );

        let output = progress.update(&RunEvent::StepOutput {
            output: "==> Downloading".into(),
        });
        assert_eq!(
            output,
            ProgressView {
                total: 2,
                completed: 0,
                current: Some("安装 Git".into()),
                output: vec!["==> Downloading".into()],
                phase: ProgressPhase::Running,
            }
        );

        let finished = progress.update(&RunEvent::StepFinished {
            index: 0,
            total: 2,
            id: "install-git".into(),
            ok: true,
        });
        assert_eq!(
            finished,
            ProgressView {
                total: 2,
                completed: 1,
                current: None,
                output: Vec::new(),
                phase: ProgressPhase::Running,
            }
        );

        let rolling_back = progress.update(&RunEvent::RollingBack { steps: 3 });
        assert_eq!(
            rolling_back,
            ProgressView {
                total: 2,
                completed: 1,
                current: Some("正在回滚 3 项改动".into()),
                output: Vec::new(),
                phase: ProgressPhase::RollingBack,
            }
        );
    }

    #[test]
    fn progress_keeps_recent_lines_instead_of_only_the_last_one() {
        let mut progress = Progress::default();
        progress.update(&RunEvent::StepStarted {
            index: 0,
            total: 1,
            id: "install-redis".into(),
            summary: "安装 Redis".into(),
        });

        for line in ["==> Downloading openssl@4", "==> Downloading redis", "==> Pouring redis"]
        {
            progress.update(&RunEvent::StepOutput {
                output: line.into(),
            });
        }

        let view = progress.update(&RunEvent::StepOutput {
            output: "==> Done".into(),
        });
        assert_eq!(
            view.output,
            vec![
                "==> Downloading openssl@4".to_string(),
                "==> Downloading redis".to_string(),
                "==> Pouring redis".to_string(),
                "==> Done".to_string(),
            ],
            "每一行都要留着，不能只剩最后一行"
        );
    }

    #[test]
    fn progress_caps_the_number_of_kept_lines() {
        let mut progress = Progress::default();
        progress.update(&RunEvent::StepStarted {
            index: 0,
            total: 1,
            id: "install-redis".into(),
            summary: "安装 Redis".into(),
        });

        let mut view = progress.update(&RunEvent::StepOutput {
            output: "line 0".into(),
        });
        for index in 1..OUTPUT_LINES + 3 {
            view = progress.update(&RunEvent::StepOutput {
                output: format!("line {index}"),
            });
        }

        assert_eq!(view.output.len(), OUTPUT_LINES);
        assert_eq!(view.output.first().map(String::as_str), Some("line 3"));
        assert_eq!(
            view.output.last().map(String::as_str),
            Some(format!("line {}", OUTPUT_LINES + 2).as_str())
        );
    }

    #[test]
    fn a_new_step_starts_with_an_empty_output_window() {
        let mut progress = Progress::default();
        progress.update(&RunEvent::StepStarted {
            index: 0,
            total: 2,
            id: "install-git".into(),
            summary: "安装 Git".into(),
        });
        progress.update(&RunEvent::StepOutput {
            output: "==> Downloading git".into(),
        });

        let next = progress.update(&RunEvent::StepStarted {
            index: 1,
            total: 2,
            id: "install-redis".into(),
            summary: "安装 Redis".into(),
        });

        assert!(
            next.output.is_empty(),
            "上一步的输出不该带进下一步：{:?}",
            next.output
        );
    }

    #[test]
    fn a_cancelled_plan_rolls_back_and_serializes_as_cancelled() {
        let token = std::sync::Arc::new(AtomicBool::new(false));
        let os = FakeOs::new();
        os.on(Command::new("brew", ["install", "git"]), output(0, ""))
            .on(Command::new("brew", ["uninstall", "git"]), output(0, ""))
            .cancels_after(Command::new("brew", ["install", "git"]), token.clone());
        let plan = Plan {
            goal: Goal::Install {
                tool: "git".into(),
                version: None,
            },
            steps: vec![planned(step(
                "install-git",
                Command::new("brew", ["install", "git"]),
                RiskLevel::UserWrite,
                uninstall("git"),
            ))],
        };
        let mut events = Vec::new();

        let execution = run_plan_with(&os, &plan, &[], &token, &mut |event| events.push(event));

        match &execution.outcome {
            OutcomeView::Cancelled { step, rollback } => {
                assert_eq!(step.as_deref(), Some("install-git"));
                assert_eq!(rollback.len(), 1);
                assert!(rollback[0].ok);
            }
            other => panic!("预期取消，实际 {other:?}"),
        }
        assert_eq!(
            os.calls().last(),
            Some(&Command::new("brew", ["uninstall", "git"]))
        );
        assert!(!events.is_empty());

        let json = serde_json::to_value(&execution).unwrap();
        assert_eq!(json["outcome"]["status"], "cancelled");
        assert_eq!(json["outcome"]["step"], "install-git");
    }

    #[test]
    fn a_repair_without_a_playbook_or_for_a_healthy_tool_is_refused() {
        let mut ctx = context();
        ctx.shell_rc = Some(ShellRc {
            path: "/Users/student/.zshrc".into(),
            contents: None,
        });

        let err = goal(Action::Repair, "mysql", None, None).unwrap_err();
        assert!(err.contains("修复要带上 playbook 标识"), "{err}");

        let mut healthy = off_path_mysql();
        healthy.on_path = true;
        healthy.health = Health::Ok;
        let err = plan_goal(
            &registry(),
            &playbooks(),
            &snapshot_with(vec![healthy]),
            &ctx,
            &goal(Action::Repair, "mysql", None, Some("mysql-off-path")).unwrap(),
        )
        .unwrap_err();
        assert!(err.contains("对不上"), "{err}");
    }
}
