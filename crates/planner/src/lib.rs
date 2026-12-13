//! 确定性 planner：目标 + 快照 + 仓库 manifest → 步骤 DAG。
//!
//! 同样的输入永远得到同样的计划：版本按 manifest 里的顺序取，命令只从
//! manifest 展开，不生成任何 URL、版本号或哈希。
//!
//! 安装与切版本走同一条链路：装目标 formula（已经装了就跳过）→ 摘掉现在生效的
//! 那个 formula 的链接 → 把目标 formula 链接进前缀 → 起服务（manifest 声明了才起）
//! → 真验证。切版本不卸载旧版本，只摘链接，回滚时再链接回去。
//!
//! 卸载只针对 Homebrew 装的软件：真实文件不在 Homebrew 前缀下的，planner 直接拒绝。
//!
//! 修复只做 playbook 里声明过的方式：把二进制所在目录写进 shell 配置的 PATH。
//! 写文件由执行器先记 journal 再写，回滚把文件恢复成原样。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use envpilot_diagnose::{symptom_of, Playbooks, RepairKind, Symptom};
use envpilot_executor::{PreparedFile, Retry, Step};
use envpilot_journal::Undo;
use envpilot_knowledge::manifest::InstallVersion;
use envpilot_knowledge::{homebrew_formula, placeholder, Manager, Manifest, Registry};
use envpilot_os::Command;
use envpilot_policy::{Approval, RiskLevel};
use envpilot_snapshot::{Health, Snapshot, ToolSnapshot};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// 装一个软件到某个版本；`version` 为空时取 manifest 里的首选版本，
    /// 已经装好又没指定版本就没有计划，指定了版本就按切版本处理。
    Install { tool: String, version: Option<String> },
    /// 卸掉一个软件；只卸 Homebrew 装的，别的不碰。
    Uninstall { tool: String },
    /// 按 playbook 修一个已装的软件；playbook 必须声明了可自动执行的修复。
    Repair { tool: String, playbook: String },
}

/// planner 需要的环境事实，由调用方从快照和 OS 适配器取。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanContext {
    /// `brew --prefix` 的结果；没装 Homebrew 时为 None。
    pub brew_prefix: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub tmp: PathBuf,
    /// Homebrew 里已经装着的 formula；决定要不要真的跑安装。
    pub installed_formulae: Vec<String>,
    /// `brew services list` 里状态为 started 的 formula；决定要不要起服务。
    pub running_services: Vec<String>,
    /// 修 PATH 时要改的 shell 配置文件；认不出 shell 或没有家目录时为 None。
    pub shell_rc: Option<ShellRc>,
    /// Windows 的用户 PATH；`Some` 表示修 PATH 改环境变量而不是 shell 配置。
    /// 非 Windows 平台、或读不出来时为 None。
    pub windows_path: Option<WindowsPath>,
    /// 这台机器上实际能跑的程序名（`pkexec`、`winget`、`apt-get` 等）。
    /// 系统包管理器的计划要先确认辅助程序在，不在就别出计划。
    pub available_programs: Vec<String>,
}

/// 用户的 shell 配置文件和它现在的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellRc {
    pub path: PathBuf,
    /// 文件不存在为 None。
    pub contents: Option<String>,
}

/// Windows 的用户 PATH（`HKCU\Environment` 里的 `Path`）。
///
/// Windows 没有 shell 配置文件可改：PATH 存在注册表里，改完由系统广播给新进程。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsPath {
    /// 原值；`None` 表示这个值还不存在，回滚时把它删掉。
    pub value: Option<String>,
    /// 原值的注册表类型（`REG_SZ` / `REG_EXPAND_SZ`），回滚按原类型写回。
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    Absent { tool: String },
    Present { tool: String },
    /// 由 executor 保证：命令退出码为 0。
    CommandSucceeds,
}

impl Condition {
    pub fn holds(&self, snapshot: &Snapshot) -> bool {
        let state = |tool: &str| {
            snapshot
                .tools
                .iter()
                .find(|entry| entry.id == tool)
                .map(|entry| entry.health)
        };
        match self {
            Self::Absent { tool } => state(tool).is_none_or(|health| health == Health::Absent),
            Self::Present { tool } => state(tool).is_some_and(|health| health != Health::Absent),
            Self::CommandSucceeds => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedStep {
    pub step: Step,
    pub depends_on: Vec<String>,
    pub precondition: Condition,
    pub postcondition: Condition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub goal: Goal,
    pub steps: Vec<PlannedStep>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlanError {
    #[error("manifest 里没有 {0}")]
    UnknownTool(String),
    #[error("{0} 没有声明可安装的版本")]
    NoVersions(String),
    #[error("{tool} 没有版本 {version}")]
    UnknownVersion { tool: String, version: String },
    #[error("{0} 已经装好了，不需要再装")]
    AlreadyInstalled(String),
    #[error("{0} 没有装，不需要卸载")]
    NotInstalled(String),
    #[error("{tool} 是 {manager} 装的，不是 Homebrew 装的，EnvPilot 不卸载它")]
    NotManagedByHomebrew { tool: String, manager: String },
    #[error("{tool} 是 {manager} 装的，不是 {expected} 装的，EnvPilot 不卸载它")]
    NotManagedByManager {
        tool: String,
        expected: String,
        manager: String,
    },
    #[error("{tool} 现在生效的就是 {formula}，不需要切换")]
    AlreadyOnVersion { tool: String, formula: String },
    #[error("playbook 里没有 {0}")]
    UnknownPlaybook(String),
    #[error("playbook {playbook} 是给 {owner} 写的，不是给 {tool} 的")]
    PlaybookNotForTool {
        playbook: String,
        owner: String,
        tool: String,
    },
    #[error("{tool} 现在的症状和 playbook {playbook} 对不上，不需要修")]
    SymptomNotPresent { tool: String, playbook: String },
    #[error("playbook {0} 没有声明可自动执行的修复")]
    NoAutomaticRepair(String),
    #[error("认不出 shell，或读不出它的配置文件，EnvPilot 不改 shell 配置")]
    NoShellRc,
    #[error("{0} 里已经有这一行了；新开的终端里生效，重启 EnvPilot 后重新扫描")]
    AlreadyInShellRc(PathBuf),
    #[error("Windows 的用户 PATH 里已经有 {0} 了；新开的程序才生效，重启 EnvPilot 后重新扫描")]
    AlreadyInUserPath(PathBuf),
    #[error("快照里没有 {0} 的解析路径，没法修 PATH")]
    NoResolvedPath(String),
    #[error("还在适配 {label}：当前只支持 Homebrew、apt 与 dnf")]
    UnsupportedManager { label: &'static str },
    #[error("这台机器上找不到 {program}：{hint}")]
    MissingProgram { program: String, hint: &'static str },
    #[error("没有安装 Homebrew，manifest 的安装器用不了")]
    MissingHomebrew,
    #[error(transparent)]
    Placeholder(#[from] placeholder::PlaceholderError),
}

pub fn plan(
    goal: &Goal,
    registry: &Registry,
    playbooks: &Playbooks,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    match goal {
        Goal::Install { tool, version } => {
            plan_install(tool, version.as_deref(), registry, snapshot, context)
        }
        Goal::Uninstall { tool } => plan_uninstall(tool, registry, snapshot, context),
        Goal::Repair { tool, playbook } => {
            plan_repair(tool, playbook, registry, playbooks, snapshot, context)
        }
    }
}

/// 安装分两条链路：Homebrew 走「装 → 链接 → 起服务 → 验证」，
/// apt / dnf 走「系统包管理器安装 → 验证」，没有链接与多版本切换。
fn plan_install(
    tool: &str,
    version: Option<&str>,
    registry: &Registry,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    let manifest = registry
        .manifest(tool)
        .ok_or_else(|| PlanError::UnknownTool(tool.to_string()))?;
    match manifest.install.manager {
        Manager::Homebrew => plan_install_homebrew(tool, version, registry, snapshot, context),
        Manager::Apt | Manager::Dnf | Manager::Winget => {
            plan_install_system(manifest, version, snapshot, context)
        }
    }
}

fn plan_install_homebrew(
    tool: &str,
    version: Option<&str>,
    registry: &Registry,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    let manifest = registry
        .manifest(tool)
        .ok_or_else(|| PlanError::UnknownTool(tool.to_string()))?;

    let present = Condition::Present {
        tool: manifest.id.clone(),
    }
    .holds(snapshot);
    if present && version.is_none() {
        return Err(PlanError::AlreadyInstalled(manifest.id.clone()));
    }

    let entry = pick_version(manifest, tool, version)?;
    let brew_prefix = context
        .brew_prefix
        .as_ref()
        .ok_or(PlanError::MissingHomebrew)?;
    let vars = vars(manifest, entry, brew_prefix, context)?;

    let state = snapshot.tools.iter().find(|item| item.id == manifest.id);
    let current_formula = state
        .and_then(|item| item.real_path.as_deref())
        .and_then(|real| homebrew_formula(real, brew_prefix));
    if present
        && state.is_some_and(|item| item.on_path)
        && current_formula.as_deref() == Some(entry.formula.as_str())
    {
        return Err(PlanError::AlreadyOnVersion {
            tool: manifest.id.clone(),
            formula: entry.formula.clone(),
        });
    }

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut previous: Option<String> = None;
    let (precondition, postcondition) = if present {
        (Condition::CommandSucceeds, Condition::CommandSucceeds)
    } else {
        (
            Condition::Absent {
                tool: manifest.id.clone(),
            },
            Condition::Present {
                tool: manifest.id.clone(),
            },
        )
    };

    // 目标 formula 已经在 Homebrew 里就不装：否则回滚会把用户原有的安装卸掉。
    if !context.installed_formulae.contains(&entry.formula) {
        chain(
            &mut steps,
            &mut previous,
            Step {
                id: format!("install-{}", manifest.id),
                summary: format!(
                    "用 {} 安装 {} {}",
                    manifest.install.manager.label(),
                    manifest.name,
                    entry.version
                ),
                command: placeholder::expand_command(&manifest.install.argv, &vars)?,
                risk: RiskLevel::UserWrite,
                approval: Approval::None,
                scope: format!("写入 Homebrew 前缀 {}", brew_prefix.display()),
                undo: Some(Undo::Run {
                    command: placeholder::expand_command(&manifest.uninstall, &vars)?,
                }),
                files: Vec::new(),
                elevated: false,
                retry: None,
            },
            precondition,
            postcondition,
        );
    }

    // 现在生效的是另一个 formula：先摘掉它的链接，否则目标版本链不进去。
    if let Some(current) = current_formula
        .as_deref()
        .filter(|current| *current != entry.formula)
    {
        chain(
            &mut steps,
            &mut previous,
            Step {
                id: format!("unlink-{current}"),
                summary: format!("取消 {current} 的链接，让位给 {}", entry.formula),
                command: Command::new("brew", ["unlink", current]),
                risk: RiskLevel::UserWrite,
                approval: Approval::None,
                scope: format!(
                    "移除 {current} 在 {} 里的链接（{current} 本身保留）",
                    brew_prefix.display()
                ),
                undo: Some(Undo::Run {
                    command: Command::new("brew", ["link", "--force", current]),
                }),
                files: Vec::new(),
                elevated: false,
                retry: None,
            },
            Condition::CommandSucceeds,
            Condition::CommandSucceeds,
        );
    }

    let mut link_args = vec!["link".to_string()];
    if entry.keg_only {
        link_args.push("--force".to_string());
    }
    link_args.push(entry.formula.clone());
    chain(
        &mut steps,
        &mut previous,
        Step {
            id: format!("link-{}", manifest.id),
            summary: format!(
                "把 {} 链接进 Homebrew 前缀，{} 之后在 PATH 里解析到它",
                entry.formula, manifest.name
            ),
            command: Command::new("brew", link_args),
            risk: RiskLevel::UserWrite,
            approval: Approval::None,
            scope: format!(
                "在 {} 里建立 {} 的链接",
                brew_prefix.display(),
                entry.formula
            ),
            undo: Some(Undo::Run {
                command: Command::new("brew", ["unlink", &entry.formula]),
            }),
            files: Vec::new(),
            elevated: false,
            retry: None,
        },
        Condition::CommandSucceeds,
        Condition::CommandSucceeds,
    );

    let mut started_service = false;
    if let Some(service) = &manifest.install.service {
        // 旧版本的服务还开着：新版本起不来，先停掉，回滚时再起回去。
        let old_service = current_formula
            .as_deref()
            .filter(|current| *current != entry.formula)
            .filter(|current| context.running_services.iter().any(|name| name == current));
        if let Some(current) = old_service {
            let mut old_vars = vars.clone();
            old_vars.insert("formula".to_string(), current.to_string());
            chain(
                &mut steps,
                &mut previous,
                Step {
                    id: format!("stop-service-{current}"),
                    summary: format!("停掉 {current} 的后台服务，否则 {} 起不来", entry.formula),
                    command: placeholder::expand_command(&service.stop, &old_vars)?,
                    risk: RiskLevel::SystemWrite,
                    approval: Approval::None,
                    scope: format!("停掉 {current} 的后台服务（改写 ~/Library/LaunchAgents）"),
                    undo: Some(Undo::Run {
                        command: placeholder::expand_command(&service.start, &old_vars)?,
                    }),
                    files: Vec::new(),
                    elevated: false,
                    retry: None,
                },
                Condition::CommandSucceeds,
                Condition::CommandSucceeds,
            );
        }

        if !context.running_services.contains(&entry.formula) {
            chain(
                &mut steps,
                &mut previous,
                Step {
                    id: "start-service".to_string(),
                    summary: format!("启动 {} 的后台服务", entry.formula),
                    command: placeholder::expand_command(&service.start, &vars)?,
                    risk: RiskLevel::SystemWrite,
                    approval: Approval::None,
                    scope: format!(
                        "把 {} 注册成后台服务并启动（改写 ~/Library/LaunchAgents）",
                        entry.formula
                    ),
                    undo: Some(Undo::Run {
                        command: placeholder::expand_command(&service.stop, &vars)?,
                    }),
                    files: Vec::new(),
                    elevated: false,
                    retry: None,
                },
                Condition::CommandSucceeds,
                Condition::CommandSucceeds,
            );
            started_service = true;
        }
    }

    for check in &manifest.verify.checks {
        let files = check
            .files
            .iter()
            .map(|file| PreparedFile {
                path: context.tmp.join(&file.name),
                contents: file.contents.clone(),
            })
            .collect();
        chain(
            &mut steps,
            &mut previous,
            Step {
                id: format!("verify-{}", check.id),
                summary: format!("验证 {}：{}", manifest.name, check.id),
                command: placeholder::expand_command(&check.argv, &vars)?,
                risk: RiskLevel::ReadOnly,
                approval: Approval::None,
                scope: format!("只读验证 {}", check.id),
                undo: None,
                files,
                // 刚启动的服务可能还没开始监听：按固定间隔重试，验证标准不变。
                elevated: false,
                retry: started_service.then_some(Retry {
                    attempts: 20,
                    delay: Duration::from_millis(300),
                }),
            },
            Condition::Present {
                tool: manifest.id.clone(),
            },
            Condition::CommandSucceeds,
        );
    }

    Ok(Plan {
        goal: Goal::Install {
            tool: manifest.id.clone(),
            version: Some(entry.version.clone()),
        },
        steps,
    })
}

/// apt / dnf：一条安装命令加真验证；系统包管理器只有一个生效版本，不切版本。
fn plan_install_system(
    manifest: &Manifest,
    version: Option<&str>,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    require_program(context, &manifest.install.argv.program)?;
    let present = snapshot
        .tools
        .iter()
        .find(|item| item.id == manifest.id)
        .is_some_and(|item| item.health != Health::Absent);
    if present {
        return Err(PlanError::AlreadyInstalled(manifest.id.clone()));
    }

    let entry = pick_version(manifest, &manifest.id, version)?;
    let vars = system_vars(entry, context);
    let manager = manifest.install.manager.label();

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut previous: Option<String> = None;

    chain(
        &mut steps,
        &mut previous,
        Step {
            id: format!("install-{}", manifest.id),
            summary: format!("用 {manager} 安装 {} {}", manifest.name, entry.version),
            command: placeholder::expand_command(&manifest.install.argv, &vars)?,
            // 系统包管理器写入 /usr：要单独确认，提交前会弹系统授权。
            risk: RiskLevel::SystemWrite,
            approval: Approval::None,
            scope: system_scope(manifest, entry, "安装"),
            undo: Some(Undo::Run {
                command: placeholder::expand_command(&manifest.uninstall, &vars)?,
            }),
            files: Vec::new(),
            elevated: false,
            retry: None,
        },
        Condition::Absent {
            tool: manifest.id.clone(),
        },
        Condition::Present {
            tool: manifest.id.clone(),
        },
    );

    // 系统包管理器装完不会自动起服务；manifest 声明了服务名才起。
    // winget 只给安装器本身提权，`sc` 这类服务控制命令得单独走提权助手。
    let needs_elevation = matches!(manifest.install.manager, Manager::Winget);
    let mut started_service = false;
    if let Some(service) = &manifest.install.service {
        if let Some(name) = &entry.service {
            let stop = placeholder::expand_command(&service.stop, &vars)?;
            chain(
                &mut steps,
                &mut previous,
                Step {
                    id: "start-service".to_string(),
                    summary: format!("启动 {name} 的后台服务"),
                    command: placeholder::expand_command(&service.start, &vars)?,
                    risk: RiskLevel::SystemWrite,
                    approval: Approval::None,
                    scope: service_scope(name, needs_elevation),
                    undo: Some(if needs_elevation {
                        Undo::RunElevated { command: stop }
                    } else {
                        Undo::Run { command: stop }
                    }),
                    files: Vec::new(),
                    elevated: needs_elevation,
                    retry: None,
                },
                Condition::CommandSucceeds,
                Condition::CommandSucceeds,
            );
            started_service = true;
        }
    }

    for check in &manifest.verify.checks {
        let files = check
            .files
            .iter()
            .map(|file| PreparedFile {
                path: context.tmp.join(&file.name),
                contents: file.contents.clone(),
            })
            .collect();
        chain(
            &mut steps,
            &mut previous,
            Step {
                id: format!("verify-{}", check.id),
                summary: format!("验证 {}：{}", manifest.name, check.id),
                command: placeholder::expand_command(&check.argv, &vars)?,
                risk: RiskLevel::ReadOnly,
                approval: Approval::None,
                scope: format!("只读验证 {}", check.id),
                undo: None,
                files,
                // 刚启动的服务可能还没开始监听：只读验证允许有限重试。
                elevated: false,
                retry: started_service.then_some(Retry {
                    attempts: 20,
                    delay: Duration::from_millis(300),
                }),
            },
            Condition::Present {
                tool: manifest.id.clone(),
            },
            Condition::CommandSucceeds,
        );
    }

    Ok(Plan {
        goal: Goal::Install {
            tool: manifest.id.clone(),
            version: Some(entry.version.clone()),
        },
        steps,
    })
}

/// 系统包管理器不需要 Homebrew 前缀：只展开 `{formula}`、`{version}`、`{tmp}`、`{home}`。
fn system_vars(
    entry: &InstallVersion,
    context: &PlanContext,
) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    vars.insert(
        "tmp".into(),
        context.tmp.display().to_string().trim_end_matches('/').to_string(),
    );
    if let Some(home) = &context.home {
        vars.insert("home".into(), home.display().to_string());
    }
    vars.insert("formula".into(), entry.formula.clone());
    vars.insert("version".into(), entry.version.clone());
    if let Some(service) = &entry.service {
        vars.insert("service".into(), service.clone());
    }
    vars
}

/// 卸载按包管理器分支：Homebrew 先停服务再 `brew uninstall`；
/// apt / dnf 直接 `remove`。都是破坏性步骤，必须单独确认。
fn plan_uninstall(
    tool: &str,
    registry: &Registry,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    let manifest = registry
        .manifest(tool)
        .ok_or_else(|| PlanError::UnknownTool(tool.to_string()))?;
    match manifest.install.manager {
        Manager::Homebrew => plan_uninstall_homebrew(tool, registry, snapshot, context),
        Manager::Apt | Manager::Dnf | Manager::Winget => {
            plan_uninstall_system(manifest, snapshot, context)
        }
    }
}

/// 起服务的影响范围；需要提权时把「会弹一次系统授权」写进去。
fn service_scope(name: &str, elevated: bool) -> String {
    broaden_service_scope(format!("启动系统服务 {name}；回滚会把它停掉"), elevated)
}

fn broaden_service_scope(scope: String, elevated: bool) -> String {
    if elevated {
        format!("{scope}；会弹一次系统授权，拒绝就不执行")
    } else {
        scope
    }
}

/// 系统包管理器的授权方式不一样：winget 默认装到用户目录，apt / dnf 写系统目录。
fn system_scope(manifest: &Manifest, entry: &InstallVersion, action: &str) -> String {
    match manifest.install.manager {
        Manager::Winget => format!(
            "用 winget {action} {}；需要时由 winget 请求系统授权",
            entry.formula
        ),
        _ => {
            let manager = manifest.install.manager.label();
            match action {
                "卸载" => format!(
                    "用 {manager} 删除 {}；回滚只会重新安装，不恢复数据目录",
                    entry.formula
                ),
                _ => format!("用 {manager} 写入系统包目录（需要系统授权）"),
            }
        }
    }
}

/// 系统包管理器的辅助程序在不在：pkexec 需要 polkit，winget 需要 App Installer。
fn require_program(context: &PlanContext, program: &str) -> Result<(), PlanError> {
    if context.available_programs.iter().any(|name| name == program) {
        return Ok(());
    }
    Err(PlanError::MissingProgram {
        program: program.to_string(),
        hint: match program {
            "pkexec" => "需要安装 polkit，或在桌面会话里运行",
            "winget" => "需要先安装 App Installer（Microsoft Store 里搜 winget）",
            "apt-get" => "这不是 Debian / Ubuntu 系发行版",
            "dnf" => "这不是 Fedora / RHEL 系发行版",
            _ => "先确认它已经安装并在 PATH 里",
        },
    })
}

/// 卸掉一个 Homebrew 装的软件：先停服务（开着才停），再 `brew uninstall`。
/// 卸载是破坏性步骤，必须单独确认；回滚只能重新安装，数据目录不恢复。
fn plan_uninstall_homebrew(
    tool: &str,
    registry: &Registry,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    let manifest = registry
        .manifest(tool)
        .ok_or_else(|| PlanError::UnknownTool(tool.to_string()))?;
    let brew_prefix = context
        .brew_prefix
        .as_ref()
        .ok_or(PlanError::MissingHomebrew)?;

    let state = snapshot
        .tools
        .iter()
        .find(|item| item.id == manifest.id)
        .filter(|item| item.health != Health::Absent)
        .ok_or_else(|| PlanError::NotInstalled(manifest.id.clone()))?;
    let formula = state
        .real_path
        .as_deref()
        .and_then(|real| homebrew_formula(real, brew_prefix))
        .ok_or_else(|| PlanError::NotManagedByHomebrew {
            tool: manifest.id.clone(),
            manager: state
                .manager
                .clone()
                .unwrap_or_else(|| "未知来源".to_string()),
        })?;

    let mut vars = base_vars(brew_prefix, context);
    vars.insert("formula".into(), formula.clone());

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut previous: Option<String> = None;

    if let Some(service) = &manifest.install.service {
        if context.running_services.contains(&formula) {
            chain(
                &mut steps,
                &mut previous,
                Step {
                    id: format!("stop-service-{formula}"),
                    summary: format!("停掉 {formula} 的后台服务，卸载前先让它退出"),
                    command: placeholder::expand_command(&service.stop, &vars)?,
                    risk: RiskLevel::SystemWrite,
                    approval: Approval::None,
                    scope: format!("停掉 {formula} 的后台服务（改写 ~/Library/LaunchAgents）"),
                    undo: Some(Undo::Run {
                        command: placeholder::expand_command(&service.start, &vars)?,
                    }),
                    files: Vec::new(),
                    elevated: false,
                    retry: None,
                },
                Condition::CommandSucceeds,
                Condition::CommandSucceeds,
            );
        }
    }

    chain(
        &mut steps,
        &mut previous,
        Step {
            id: format!("uninstall-{}", manifest.id),
            summary: format!(
                "用 {} 卸载 {}（{}）",
                manifest.install.manager.label(),
                manifest.name,
                formula
            ),
            command: placeholder::expand_command(&manifest.uninstall, &vars)?,
            risk: RiskLevel::Destructive,
            approval: Approval::None,
            scope: format!(
                "删除 {} 里 {formula} 的全部文件；回滚只会重新安装，不恢复数据目录",
                brew_prefix.display()
            ),
            undo: Some(Undo::Run {
                command: placeholder::expand_command(&manifest.install.argv, &vars)?,
            }),
            files: Vec::new(),
            elevated: false,
            retry: None,
        },
        Condition::Present {
            tool: manifest.id.clone(),
        },
        Condition::Absent {
            tool: manifest.id.clone(),
        },
    );

    Ok(Plan {
        goal: Goal::Uninstall {
            tool: manifest.id.clone(),
        },
        steps,
    })
}

/// apt / dnf：一条 remove 命令；没有 Homebrew 的链接要摘，也没有服务要停。
fn plan_uninstall_system(
    manifest: &Manifest,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    require_program(context, &manifest.uninstall.program)?;
    let state = snapshot
        .tools
        .iter()
        .find(|item| item.id == manifest.id && item.health != Health::Absent)
        .ok_or_else(|| PlanError::NotInstalled(manifest.id.clone()))?;
    // 只卸这个包管理器自己装的：winget 清单里的 node 可能是 nvm 装的，
    // apt 清单里的 python 可能是自己编译的，这时那条卸载命令删不到它、还可能删错东西。
    let expected = manifest.install.manager.snapshot_label();
    if state.manager.as_deref() != Some(expected) {
        return Err(PlanError::NotManagedByManager {
            tool: manifest.id.clone(),
            expected: expected.to_string(),
            manager: state
                .manager
                .clone()
                .unwrap_or_else(|| "未知来源".to_string()),
        });
    }

    let entry = manifest
        .install
        .versions
        .first()
        .ok_or_else(|| PlanError::NoVersions(manifest.id.clone()))?;
    let vars = system_vars(entry, context);
    let manager = manifest.install.manager.label();

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut previous: Option<String> = None;

    // 先停服务再删包：服务退出后再卸载，避免留下跑着的孤儿进程。
    // winget 的 service 步和安装时一样要单独提权。
    let needs_elevation = matches!(manifest.install.manager, Manager::Winget);
    if let Some(service) = &manifest.install.service {
        if let Some(name) = &entry.service {
            let start = placeholder::expand_command(&service.start, &vars)?;
            chain(
                &mut steps,
                &mut previous,
                Step {
                    id: format!("stop-service-{name}"),
                    summary: format!("停掉 {name} 的后台服务，卸载前先让它退出"),
                    command: placeholder::expand_command(&service.stop, &vars)?,
                    risk: RiskLevel::SystemWrite,
                    approval: Approval::None,
                    scope: broaden_service_scope(format!("停掉系统服务 {name}"), needs_elevation),
                    undo: Some(if needs_elevation {
                        Undo::RunElevated { command: start }
                    } else {
                        Undo::Run { command: start }
                    }),
                    files: Vec::new(),
                    elevated: needs_elevation,
                    retry: None,
                },
                Condition::CommandSucceeds,
                Condition::CommandSucceeds,
            );
        }
    }

    chain(
        &mut steps,
        &mut previous,
        Step {
            id: format!("uninstall-{}", manifest.id),
            summary: format!("用 {manager} 卸载 {}（{}）", manifest.name, entry.formula),
            command: placeholder::expand_command(&manifest.uninstall, &vars)?,
            risk: RiskLevel::Destructive,
            approval: Approval::None,
            scope: system_scope(manifest, entry, "卸载"),
            undo: Some(Undo::Run {
                command: placeholder::expand_command(&manifest.install.argv, &vars)?,
            }),
            files: Vec::new(),
            elevated: false,
            retry: None,
        },
        Condition::Present {
            tool: manifest.id.clone(),
        },
        Condition::Absent {
            tool: manifest.id.clone(),
        },
    );

    Ok(Plan {
        goal: Goal::Uninstall {
            tool: manifest.id.clone(),
        },
        steps,
    })
}

/// 按 playbook 修一个已装的软件。playbook 必须存在、适用于这个软件、
/// 声明了可自动执行的修复，而且软件现在确实还有这个症状。
fn plan_repair(
    tool: &str,
    playbook_id: &str,
    registry: &Registry,
    playbooks: &Playbooks,
    snapshot: &Snapshot,
    context: &PlanContext,
) -> Result<Plan, PlanError> {
    let manifest = registry
        .manifest(tool)
        .ok_or_else(|| PlanError::UnknownTool(tool.to_string()))?;
    let playbook = playbooks
        .all()
        .find(|playbook| playbook.id == playbook_id)
        .ok_or_else(|| PlanError::UnknownPlaybook(playbook_id.to_string()))?;
    if let Some(owner) = playbook
        .tool
        .as_deref()
        .filter(|owner| *owner != manifest.id)
    {
        return Err(PlanError::PlaybookNotForTool {
            playbook: playbook.id.clone(),
            owner: owner.to_string(),
            tool: manifest.id.clone(),
        });
    }

    let state = snapshot
        .tools
        .iter()
        .find(|item| item.id == manifest.id)
        .filter(|item| item.health != Health::Absent)
        .ok_or_else(|| PlanError::NotInstalled(manifest.id.clone()))?;
    if symptom_of(state) != Some(playbook.symptom) {
        return Err(PlanError::SymptomNotPresent {
            tool: manifest.id.clone(),
            playbook: playbook.id.clone(),
        });
    }

    let steps = match playbook.repair {
        None => return Err(PlanError::NoAutomaticRepair(playbook.id.clone())),
        // Windows 没有 shell 配置文件：PATH 在注册表里，改法完全不同。
        Some(RepairKind::Path) if context.windows_path.is_some() => {
            windows_path_steps(manifest, state, context)?
        }
        Some(RepairKind::Path) => path_steps(manifest, state, context)?,
    };

    Ok(Plan {
        goal: Goal::Repair {
            tool: manifest.id.clone(),
            playbook: playbook.id.clone(),
        },
        steps,
    })
}

/// 把二进制所在目录写进 shell 配置的 PATH：追加一行，再用 grep 确认这一行真的在文件里。
/// 写文件由执行器先记 journal 再写，回滚把文件恢复成原样。
fn path_steps(
    manifest: &Manifest,
    state: &ToolSnapshot,
    context: &PlanContext,
) -> Result<Vec<PlannedStep>, PlanError> {
    let dir = path_dir(manifest, state)?;
    let rc = context.shell_rc.as_ref().ok_or(PlanError::NoShellRc)?;
    let line = format!("export PATH=\"{}:$PATH\"", dir.display());

    if rc
        .contents
        .as_deref()
        .is_some_and(|contents| contents.lines().any(|existing| existing.trim() == line))
    {
        return Err(PlanError::AlreadyInShellRc(rc.path.clone()));
    }

    let mut contents = rc.contents.clone().unwrap_or_default();
    if !contents.is_empty() && !contents.ends_with('\n') {
        contents.push('\n');
    }
    contents.push_str(&line);
    contents.push('\n');

    Ok(vec![PlannedStep {
        step: Step {
            id: format!("path-{}", manifest.id),
            summary: format!(
                "把 {} 加进 {} 的 PATH，并确认这一行写进去了",
                dir.display(),
                rc.path.display()
            ),
            command: Command::new(
                "grep",
                ["-Fxq", line.as_str(), rc.path.to_string_lossy().as_ref()],
            ),
            risk: RiskLevel::UserWrite,
            approval: Approval::None,
            scope: format!(
                "改写 {}（末尾追加一行）；回滚把文件恢复成原样。新开的终端窗口才生效，EnvPilot 自己继承的 PATH 不会变。",
                rc.path.display()
            ),
            undo: Some(Undo::RestoreFile {
                path: rc.path.clone(),
                previous: rc.contents.clone(),
            }),
            files: vec![PreparedFile {
                path: rc.path.clone(),
                contents,
            }],
            elevated: false,
            retry: None,
        },
        depends_on: Vec::new(),
        precondition: Condition::Present {
            tool: manifest.id.clone(),
        },
        postcondition: Condition::CommandSucceeds,
    }])
}

/// Windows 上修 PATH：把目录前置到 `HKCU\Environment` 的 `Path`，再读注册表确认写进去了。
///
/// 原值和原类型先随 journal 记下，回滚把原值写回；原本没有这个值就删掉。
/// 写的是当前用户的 PATH，不是系统 PATH：不需要管理员，也不影响别的账户。
fn windows_path_steps(
    manifest: &Manifest,
    state: &ToolSnapshot,
    context: &PlanContext,
) -> Result<Vec<PlannedStep>, PlanError> {
    let dir = path_dir(manifest, state)?;
    let user_path = context
        .windows_path
        .as_ref()
        .ok_or(PlanError::NoShellRc)?;
    let dir_text = dir.to_string_lossy().into_owned();

    if user_path.value.as_deref().is_some_and(|value| {
        value
            .split(';')
            .map(str::trim)
            .any(|entry| !entry.is_empty() && entry.eq_ignore_ascii_case(&dir_text))
    }) {
        return Err(PlanError::AlreadyInUserPath(dir));
    }

    let original = user_path.value.clone().unwrap_or_default();
    let new_value = if original.trim().is_empty() {
        dir_text.clone()
    } else {
        format!("{dir_text};{original}")
    };
    // 注册表原值只有回滚时才知道该怎么恢复：有就按原类型写回，没有就删掉这个值。
    let undo = match user_path.value.as_deref() {
        Some(previous) => Undo::Run {
            command: Command::new(
                "reg",
                [
                    "add",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/t",
                    user_path.kind.as_str(),
                    "/d",
                    previous,
                    "/f",
                ],
            ),
        },
        None => Undo::Run {
            command: Command::new("reg", ["delete", "HKCU\\Environment", "/v", "Path", "/f"]),
        },
    };

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut previous = None;
    chain(
        &mut steps,
        &mut previous,
        Step {
            id: format!("path-{}", manifest.id),
            summary: format!("把 {} 加到 Windows 用户 PATH 的最前面", dir.display()),
            command: Command::new(
                "reg",
                [
                    "add",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/t",
                    "REG_EXPAND_SZ",
                    "/d",
                    new_value.as_str(),
                    "/f",
                ],
            ),
            risk: RiskLevel::UserWrite,
            approval: Approval::None,
            scope: "改写 HKCU\\Environment 里的 Path（在开头加一行）；回滚写回原值。EnvPilot 自己立即生效；执行完会广播一次环境变更，收到通知的程序重新读取 PATH，没响应的仍要重启。".to_string(),
            undo: Some(undo),
            files: Vec::new(),
            elevated: false,
            retry: None,
        },
        Condition::Present {
            tool: manifest.id.clone(),
        },
        Condition::CommandSucceeds,
    );

    // 真验证：读回注册表里的 PATH，确认这个目录真的在里面。
    chain(
        &mut steps,
        &mut previous,
        Step {
            id: format!("verify-path-{}", manifest.id),
            summary: format!("读注册表确认 {} 已经在用户 PATH 里", dir.display()),
            command: Command::new(
                "reg",
                [
                    "query",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/f",
                    dir_text.as_str(),
                    "/d",
                ],
            ),
            risk: RiskLevel::ReadOnly,
            approval: Approval::None,
            scope: "只读：读 HKCU\\Environment 里的 Path".to_string(),
            undo: None,
            files: Vec::new(),
            elevated: false,
            retry: None,
        },
        Condition::CommandSucceeds,
        Condition::CommandSucceeds,
    );

    Ok(steps)
}

/// 要前置的目录：不在 PATH 时用解析到的那条二进制所在目录；
/// 被阴影遮住时用「被遮住的那份」的目录——那才是 manifest 认定的目标，
/// 前置遮挡者的目录不会改变解析结果，等于没修。
fn path_dir(manifest: &Manifest, state: &ToolSnapshot) -> Result<PathBuf, PlanError> {
    let resolved = state
        .resolved_path
        .as_deref()
        .ok_or_else(|| PlanError::NoResolvedPath(manifest.id.clone()))?;

    let target: &Path = if symptom_of(state) == Some(Symptom::Shadowed) {
        state
            .candidates
            .iter()
            .filter(|candidate| candidate.on_path)
            .filter(|candidate| candidate.path != Path::new(resolved))
            .filter(|candidate| candidate.path.file_name() == Path::new(resolved).file_name())
            .find(|candidate| candidate.manager == manifest.install.manager.snapshot_label())
            .map(|candidate| candidate.path.as_path())
            .ok_or_else(|| PlanError::NoResolvedPath(manifest.id.clone()))?
    } else {
        Path::new(resolved)
    };

    target
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| PlanError::NoResolvedPath(manifest.id.clone()))
}

/// 把一步接到链尾：上一步就是它的依赖。
fn chain(
    steps: &mut Vec<PlannedStep>,
    previous: &mut Option<String>,
    step: Step,
    precondition: Condition,
    postcondition: Condition,
) {
    let depends_on = previous.clone().into_iter().collect();
    *previous = Some(step.id.clone());
    steps.push(PlannedStep {
        step,
        depends_on,
        precondition,
        postcondition,
    });
}

fn pick_version<'a>(
    manifest: &'a Manifest,
    tool: &str,
    version: Option<&str>,
) -> Result<&'a InstallVersion, PlanError> {
    match version {
        Some(wanted) => manifest
            .install
            .versions
            .iter()
            .find(|entry| entry.version == wanted)
            .ok_or_else(|| PlanError::UnknownVersion {
                tool: tool.to_string(),
                version: wanted.to_string(),
            }),
        None => manifest
            .install
            .versions
            .first()
            .ok_or_else(|| PlanError::NoVersions(tool.to_string())),
    }
}

fn vars(
    manifest: &Manifest,
    entry: &InstallVersion,
    brew_prefix: &Path,
    context: &PlanContext,
) -> Result<BTreeMap<String, String>, PlanError> {
    let mut vars = base_vars(brew_prefix, context);
    vars.insert("formula".into(), entry.formula.clone());
    vars.insert("version".into(), entry.version.clone());

    // 验证跑的是刚链接进前缀的那条，不走 PATH：PATH 里更靠前的同名二进制可能还是别的版本。
    let primary = entry
        .binaries
        .first()
        .or_else(|| manifest.detect.binaries.first())
        .ok_or_else(|| PlanError::NoVersions(manifest.id.clone()))?;
    vars.insert(
        "binary".into(),
        brew_prefix.join("bin").join(primary).display().to_string(),
    );
    Ok(vars)
}

fn base_vars(brew_prefix: &Path, context: &PlanContext) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    vars.insert("brew_prefix".into(), brew_prefix.display().to_string());
    // macOS 的 TMPDIR 以斜杠结尾，不去掉的话 `{tmp}/x` 会拼出双斜杠。
    vars.insert(
        "tmp".into(),
        context.tmp.display().to_string().trim_end_matches('/').to_string(),
    );
    if let Some(home) = &context.home {
        vars.insert("home".into(), home.display().to_string());
    }
    vars
}

#[cfg(test)]
mod tests {
    use envpilot_knowledge::{Category, Manager, Platform};
    use envpilot_snapshot::{Candidate, SystemInfo, ToolSnapshot};

    use super::*;

    const MYSQL_9_7: &str = "/opt/homebrew/Cellar/mysql@9.7/9.7.4.1/bin/mysql";
    const MYSQL_8_4: &str = "/opt/homebrew/Cellar/mysql@8.4/8.4.13.1/bin/mysql";

    fn machine(tools: Vec<ToolSnapshot>) -> Snapshot {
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

    fn absent() -> Snapshot {
        machine(Vec::new())
    }

    /// 现在解析到 `real_path` 的 MySQL。
    fn installed(real_path: &str, version: &str) -> ToolSnapshot {
        ToolSnapshot {
            id: "mysql".into(),
            name: "MySQL".into(),
            name_en: "MySQL".into(),
            category: Category::Database,
            version: Some(version.to_string()),
            resolved_path: Some("/opt/homebrew/bin/mysql".into()),
            real_path: Some(real_path.into()),
            manager: Some("Homebrew".into()),
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        }
    }

    /// 装了但不在 PATH 的 MySQL（官方安装包）。
    fn off_path() -> ToolSnapshot {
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
            note: Some("已安装但不在 PATH".into()),
            candidates: Vec::new(),
        }
    }

    /// Homebrew 的 python3 被官方安装包的同名二进制遮住。
    fn shadowed_python() -> ToolSnapshot {
        let resolved = "/Library/Frameworks/Python.framework/Versions/3.14/bin/python3";
        let homebrew = "/opt/homebrew/bin/python3";
        ToolSnapshot {
            id: "python".into(),
            name: "Python".into(),
            name_en: "Python".into(),
            category: Category::Language,
            version: Some("3.14.8".into()),
            resolved_path: Some(resolved.into()),
            real_path: Some(resolved.into()),
            manager: Some("Python 官方安装包".into()),
            on_path: true,
            health: Health::Warning,
            shadowed_by: Some(format!(
                "{resolved}（Python 官方安装包，遮住 Homebrew 的 3.15.2）"
            )),
            note: None,
            candidates: vec![
                Candidate {
                    path: resolved.into(),
                    real_path: resolved.into(),
                    manager: "Python 官方安装包".into(),
                    version: Some("3.14.8".into()),
                    on_path: true,
                    probe_error: None,
                },
                Candidate {
                    path: homebrew.into(),
                    real_path: "/opt/homebrew/Cellar/python@3.15/3.15.2/bin/python3".into(),
                    manager: "Homebrew".into(),
                    version: Some("3.15.2".into()),
                    on_path: true,
                    probe_error: None,
                },
            ],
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

    fn context_with_rc(contents: Option<&str>) -> PlanContext {
        PlanContext {
            shell_rc: Some(ShellRc {
                path: "/Users/student/.zshrc".into(),
                contents: contents.map(str::to_string),
            }),
            ..context()
        }
    }

    fn windows_context(path: Option<&str>) -> PlanContext {
        PlanContext {
            windows_path: Some(WindowsPath {
                value: path.map(str::to_string),
                kind: "REG_EXPAND_SZ".into(),
            }),
            ..context()
        }
    }

    fn windows_registry() -> Registry {
        Registry::load_for_manager(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests"),
            Platform::Windows,
            Some(Manager::Winget),
        )
        .expect("Windows manifest 必须能加载")
    }

    /// Windows 上装了但不在 PATH 的 Git。路径用正斜杠：测试在 macOS 上跑，
    /// `Path` 只认 `/` 当分隔符，反斜杠会被当成普通字符。
    fn windows_off_path_git() -> ToolSnapshot {
        ToolSnapshot {
            id: "git".into(),
            name: "Git".into(),
            name_en: "Git".into(),
            category: Category::Tool,
            version: Some("2.47.1".into()),
            resolved_path: Some("C:/Program Files/Git/cmd/git.exe".into()),
            real_path: Some("C:/Program Files/Git/cmd/git.exe".into()),
            manager: Some("Git for Windows".into()),
            on_path: false,
            health: Health::Warning,
            shadowed_by: None,
            note: Some("已安装但不在 PATH".into()),
            candidates: Vec::new(),
        }
    }

    /// 这些用例全是 Homebrew 形状的：清单固定成 macOS 的，CI 跑在 Linux / Windows 上也不会加载成 apt / winget。
    fn registry() -> Registry {
        Registry::embedded_for(Platform::Macos, None).expect("内嵌 manifest 必须能加载")
    }

    fn playbooks() -> Playbooks {
        Playbooks::embedded().expect("内嵌 playbook 必须能加载")
    }

    fn ids(plan: &Plan) -> Vec<&str> {
        plan.steps
            .iter()
            .map(|planned| planned.step.id.as_str())
            .collect()
    }

    #[test]
    fn the_same_goal_and_snapshot_produce_the_same_plan() {
        let goal = Goal::Install {
            tool: "mysql".into(),
            version: None,
        };
        let first = plan(&goal, &registry(), &playbooks(), &absent(), &context()).unwrap();
        let second = plan(&goal, &registry(), &playbooks(), &absent(), &context()).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            ids(&first),
            ["install-mysql", "link-mysql", "start-service", "verify-select-one"]
        );
    }

    // 假适配器按宿主分隔符拼 `/opt/homebrew/bin/...`：Windows 上对不上注册的命令。
    #[cfg(unix)]
    #[test]
    fn an_install_links_the_formula_and_verifies_the_linked_binary() {
        let plan = plan(
            &Goal::Install {
                tool: "mysql".into(),
                version: Some("9.7.4.1".into()),
            },
            &registry(),
            &playbooks(),
            &absent(),
            &context(),
        )
        .unwrap();

        let install = &plan.steps[0];
        assert_eq!(install.step.command, Command::new("brew", ["install", "mysql@9.7"]));
        assert_eq!(install.step.risk, RiskLevel::UserWrite);
        assert_eq!(
            install.step.undo,
            Some(Undo::Run {
                command: Command::new("brew", ["uninstall", "mysql@9.7"]),
            })
        );

        let link = &plan.steps[1];
        assert_eq!(link.step.command, Command::new("brew", ["link", "--force", "mysql@9.7"]));
        assert_eq!(
            link.step.undo,
            Some(Undo::Run {
                command: Command::new("brew", ["unlink", "mysql@9.7"]),
            })
        );
        assert_eq!(link.depends_on, vec!["install-mysql".to_string()]);

        // 起服务是系统态写：没单独确认就不能执行，回滚时停掉。
        let start = &plan.steps[2];
        assert_eq!(
            start.step.command,
            Command::new("brew", ["services", "start", "mysql@9.7"])
        );
        assert_eq!(start.step.risk, RiskLevel::SystemWrite);
        assert_eq!(
            start.step.undo,
            Some(Undo::Run {
                command: Command::new("brew", ["services", "stop", "mysql@9.7"]),
            })
        );

        // 验证跑前缀里刚链接的那条，不是 PATH 里碰巧解析到的那条。
        let verify = &plan.steps[3];
        assert_eq!(
            verify.step.command,
            Command::new(
                "/opt/homebrew/bin/mysql",
                [
                    "--user=root",
                    "--batch",
                    "--skip-column-names",
                    "--execute",
                    "SELECT 1"
                ]
            )
        );
        assert_eq!(verify.step.risk, RiskLevel::ReadOnly);
        assert_eq!(verify.depends_on, vec!["start-service".to_string()]);
        // 服务刚启动，验证要允许重试，避免「启动已返回、端口还没监听」的竞态。
        assert!(verify.step.retry.is_some());
        assert_eq!(install.step.retry, None);
    }

    #[test]
    fn a_formula_already_in_homebrew_is_not_installed_again() {
        let mut ctx = context();
        ctx.installed_formulae = vec!["mysql@9.7".into()];

        let plan = plan(
            &Goal::Install {
                tool: "mysql".into(),
                version: None,
            },
            &registry(),
            &playbooks(),
            &absent(),
            &ctx,
        )
        .unwrap();

        assert_eq!(
            ids(&plan),
            ["link-mysql", "start-service", "verify-select-one"]
        );
    }

    #[test]
    fn a_service_that_is_already_running_is_left_alone() {
        let mut ctx = context();
        ctx.installed_formulae = vec!["mysql@9.7".into()];
        ctx.running_services = vec!["mysql@9.7".into()];

        let plan = plan(
            &Goal::Install {
                tool: "mysql".into(),
                version: None,
            },
            &registry(),
            &playbooks(),
            &absent(),
            &ctx,
        )
        .unwrap();

        assert_eq!(ids(&plan), ["link-mysql", "verify-select-one"]);
        // 服务本来就在跑，验证不需要重试。
        assert_eq!(plan.steps[1].step.retry, None);
    }

    #[test]
    fn switching_versions_unlinks_the_current_formula_and_stops_its_service() {
        let mut ctx = context();
        ctx.installed_formulae = vec!["mysql@8.4".into()];
        ctx.running_services = vec!["mysql@8.4".into()];

        let plan = plan(
            &Goal::Install {
                tool: "mysql".into(),
                version: Some("9.7.4.1".into()),
            },
            &registry(),
            &playbooks(),
            &machine(vec![installed(MYSQL_8_4, "8.4.13.1")]),
            &ctx,
        )
        .unwrap();

        assert_eq!(
            ids(&plan),
            [
                "install-mysql",
                "unlink-mysql@8.4",
                "link-mysql",
                "stop-service-mysql@8.4",
                "start-service",
                "verify-select-one"
            ]
        );

        // 旧版本只摘链接、不卸载；回滚时把链接和服务都还回去。
        let unlink = &plan.steps[1];
        assert_eq!(unlink.step.command, Command::new("brew", ["unlink", "mysql@8.4"]));
        assert_eq!(
            unlink.step.undo,
            Some(Undo::Run {
                command: Command::new("brew", ["link", "--force", "mysql@8.4"]),
            })
        );
        let stop = &plan.steps[3];
        assert_eq!(
            stop.step.command,
            Command::new("brew", ["services", "stop", "mysql@8.4"])
        );
        assert_eq!(stop.step.risk, RiskLevel::SystemWrite);
        assert_eq!(
            stop.step.undo,
            Some(Undo::Run {
                command: Command::new("brew", ["services", "start", "mysql@8.4"]),
            })
        );
    }

    #[test]
    fn switching_to_a_formula_that_is_already_installed_skips_the_install() {
        let mut ctx = context();
        ctx.installed_formulae = vec!["mysql@8.4".into(), "mysql@9.7".into()];

        let plan = plan(
            &Goal::Install {
                tool: "mysql".into(),
                version: Some("9.7.4.1".into()),
            },
            &registry(),
            &playbooks(),
            &machine(vec![installed(MYSQL_8_4, "8.4.13.1")]),
            &ctx,
        )
        .unwrap();

        assert_eq!(
            ids(&plan),
            [
                "unlink-mysql@8.4",
                "link-mysql",
                "start-service",
                "verify-select-one"
            ]
        );
    }

    #[test]
    fn the_version_already_in_effect_is_refused() {
        assert_eq!(
            plan(
                &Goal::Install {
                    tool: "mysql".into(),
                    version: Some("9.7.4.1".into()),
                },
                &registry(),
                &playbooks(),
                &machine(vec![installed(MYSQL_9_7, "9.7.4.1")]),
                &context()
            ),
            Err(PlanError::AlreadyOnVersion {
                tool: "mysql".into(),
                formula: "mysql@9.7".into(),
            })
        );
    }

    #[test]
    fn an_installed_tool_without_a_version_is_not_planned_again() {
        assert_eq!(
            plan(
                &Goal::Install {
                    tool: "mysql".into(),
                    version: None
                },
                &registry(),
                &playbooks(),
                &machine(vec![installed(MYSQL_9_7, "9.7.4.1")]),
                &context()
            ),
            Err(PlanError::AlreadyInstalled("mysql".into()))
        );
    }

    #[test]
    fn unknown_tools_and_versions_are_rejected() {
        assert_eq!(
            plan(
                &Goal::Install {
                    tool: "deno".into(),
                    version: None
                },
                &registry(),
                &playbooks(),
                &absent(),
                &context()
            ),
            Err(PlanError::UnknownTool("deno".into()))
        );
        assert_eq!(
            plan(
                &Goal::Install {
                    tool: "mysql".into(),
                    version: Some("5.7".into())
                },
                &registry(),
                &playbooks(),
                &absent(),
                &context()
            ),
            Err(PlanError::UnknownVersion {
                tool: "mysql".into(),
                version: "5.7".into()
            })
        );
    }

    #[test]
    fn without_homebrew_there_is_no_install_plan() {
        let mut ctx = context();
        ctx.brew_prefix = None;
        assert_eq!(
            plan(
                &Goal::Install {
                    tool: "mysql".into(),
                    version: None
                },
                &registry(),
                &playbooks(),
                &absent(),
                &ctx
            ),
            Err(PlanError::MissingHomebrew)
        );
    }

    #[test]
    fn uninstalling_stops_a_running_service_then_removes_the_formula() {
        let mut ctx = context();
        ctx.installed_formulae = vec!["mysql@9.7".into()];
        ctx.running_services = vec!["mysql@9.7".into()];

        let plan = plan(
            &Goal::Uninstall {
                tool: "mysql".into(),
            },
            &registry(),
            &playbooks(),
            &machine(vec![installed(MYSQL_9_7, "9.7.4.1")]),
            &ctx,
        )
        .unwrap();

        assert_eq!(ids(&plan), ["stop-service-mysql@9.7", "uninstall-mysql"]);
        let stop = &plan.steps[0];
        assert_eq!(
            stop.step.command,
            Command::new("brew", ["services", "stop", "mysql@9.7"])
        );
        assert_eq!(stop.step.risk, RiskLevel::SystemWrite);

        let uninstall = &plan.steps[1];
        assert_eq!(
            uninstall.step.command,
            Command::new("brew", ["uninstall", "mysql@9.7"])
        );
        assert_eq!(uninstall.step.risk, RiskLevel::Destructive);
        assert_eq!(uninstall.depends_on, vec!["stop-service-mysql@9.7"]);
        // 回滚只能重新安装；数据目录不恢复，所以影响范围里要写明。
        assert_eq!(
            uninstall.step.undo,
            Some(Undo::Run {
                command: Command::new("brew", ["install", "mysql@9.7"]),
            })
        );
        assert!(uninstall.step.scope.contains("不恢复数据目录"));
    }

    #[test]
    fn a_service_that_is_not_running_is_not_stopped() {
        let plan = plan(
            &Goal::Uninstall {
                tool: "mysql".into(),
            },
            &registry(),
            &playbooks(),
            &machine(vec![installed(MYSQL_9_7, "9.7.4.1")]),
            &context(),
        )
        .unwrap();

        assert_eq!(ids(&plan), ["uninstall-mysql"]);
    }

    #[test]
    fn only_homebrew_installs_are_uninstalled() {
        let mut manual = installed(MYSQL_9_7, "9.7.4.1");
        manual.real_path = Some("/usr/local/mysql/bin/mysql".into());
        manual.manager = Some("MySQL 官方安装包".into());

        assert_eq!(
            plan(
                &Goal::Uninstall {
                    tool: "mysql".into()
                },
                &registry(),
                &playbooks(),
                &machine(vec![manual]),
                &context()
            ),
            Err(PlanError::NotManagedByHomebrew {
                tool: "mysql".into(),
                manager: "MySQL 官方安装包".into(),
            })
        );
    }

    #[test]
    fn nothing_to_uninstall_when_the_tool_is_absent_or_unknown() {
        assert_eq!(
            plan(
                &Goal::Uninstall {
                    tool: "mysql".into()
                },
                &registry(),
                &playbooks(),
                &absent(),
                &context()
            ),
            Err(PlanError::NotInstalled("mysql".into()))
        );
        assert_eq!(
            plan(
                &Goal::Uninstall {
                    tool: "deno".into()
                },
                &registry(),
                &playbooks(),
                &absent(),
                &context()
            ),
            Err(PlanError::UnknownTool("deno".into()))
        );
    }

    #[test]
    fn repairing_an_off_path_tool_appends_its_directory_to_the_shell_rc() {
        let plan = plan(
            &Goal::Repair {
                tool: "mysql".into(),
                playbook: "mysql-off-path".into(),
            },
            &registry(),
            &playbooks(),
            &machine(vec![off_path()]),
            &context_with_rc(Some("export EDITOR=vim\n")),
        )
        .unwrap();

        assert_eq!(ids(&plan), ["path-mysql"]);
        let step = &plan.steps[0].step;
        assert_eq!(
            step.command,
            Command::new(
                "grep",
                [
                    "-Fxq",
                    "export PATH=\"/usr/local/mysql/bin:$PATH\"",
                    "/Users/student/.zshrc"
                ]
            )
        );
        assert_eq!(step.risk, RiskLevel::UserWrite);
        assert_eq!(
            step.files,
            vec![PreparedFile {
                path: "/Users/student/.zshrc".into(),
                contents: "export EDITOR=vim\nexport PATH=\"/usr/local/mysql/bin:$PATH\"\n".into(),
            }]
        );
        assert_eq!(
            step.undo,
            Some(Undo::RestoreFile {
                path: "/Users/student/.zshrc".into(),
                previous: Some("export EDITOR=vim\n".into()),
            })
        );
        assert!(
            step.scope.contains("新开的终端窗口才生效"),
            "{}",
            step.scope
        );
        assert_eq!(
            plan.steps[0].precondition,
            Condition::Present {
                tool: "mysql".into()
            }
        );
    }

    #[test]
    fn repairing_a_shadowed_tool_fronts_the_hidden_copy_directory() {
        let plan = plan(
            &Goal::Repair {
                tool: "python".into(),
                playbook: "shadowed-binary".into(),
            },
            &registry(),
            &playbooks(),
            &machine(vec![shadowed_python()]),
            &context_with_rc(Some("export EDITOR=vim\n")),
        )
        .unwrap();

        assert_eq!(ids(&plan), ["path-python"]);
        let step = &plan.steps[0].step;
        // 前置的是被遮住的 Homebrew 目录，不是当前解析到的官方安装包目录。
        assert_eq!(
            step.command,
            Command::new(
                "grep",
                [
                    "-Fxq",
                    "export PATH=\"/opt/homebrew/bin:$PATH\"",
                    "/Users/student/.zshrc"
                ]
            )
        );
        assert_eq!(
            step.files[0].contents,
            "export EDITOR=vim\nexport PATH=\"/opt/homebrew/bin:$PATH\"\n"
        );
    }

    #[test]
    fn windows_repair_fronts_the_directory_in_the_user_path_and_restores_it() {
        let original = "C:\\Windows;C:\\Users\\student\\AppData\\Local\\Microsoft\\WindowsApps";
        let plan = plan(
            &Goal::Repair {
                tool: "git".into(),
                playbook: "off-path".into(),
            },
            &windows_registry(),
            &playbooks(),
            &machine(vec![windows_off_path_git()]),
            &windows_context(Some(original)),
        )
        .unwrap();

        assert_eq!(ids(&plan), ["path-git", "verify-path-git"]);
        let write = &plan.steps[0].step;
        assert_eq!(
            write.command,
            Command::new(
                "reg",
                [
                    "add",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/t",
                    "REG_EXPAND_SZ",
                    "/d",
                    "C:/Program Files/Git/cmd;C:\\Windows;C:\\Users\\student\\AppData\\Local\\Microsoft\\WindowsApps",
                    "/f",
                ]
            )
        );
        assert_eq!(write.risk, RiskLevel::UserWrite);
        assert!(write.files.is_empty(), "Windows 上不写文件，改注册表");
        // 回滚按原类型写回原值，不是删掉重来。
        assert_eq!(
            write.undo,
            Some(Undo::Run {
                command: Command::new(
                    "reg",
                    [
                        "add",
                        "HKCU\\Environment",
                        "/v",
                        "Path",
                        "/t",
                        "REG_EXPAND_SZ",
                        "/d",
                        original,
                        "/f",
                    ]
                ),
            })
        );
        assert!(
            write.scope.contains("广播一次环境变更"),
            "{}",
            write.scope
        );

        // 真验证：读回注册表里的 Path，不是只看命令退出码。
        let verify = &plan.steps[1].step;
        assert_eq!(verify.risk, RiskLevel::ReadOnly);
        assert_eq!(
            verify.command,
            Command::new(
                "reg",
                [
                    "query",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/f",
                    "C:/Program Files/Git/cmd",
                    "/d",
                ]
            )
        );
        assert_eq!(plan.steps[1].depends_on, ["path-git"]);
    }

    #[test]
    fn windows_repair_deletes_the_value_it_created_when_there_was_none() {
        let plan = plan(
            &Goal::Repair {
                tool: "git".into(),
                playbook: "off-path".into(),
            },
            &windows_registry(),
            &playbooks(),
            &machine(vec![windows_off_path_git()]),
            &windows_context(None),
        )
        .unwrap();

        let write = &plan.steps[0].step;
        assert_eq!(
            write.command,
            Command::new(
                "reg",
                [
                    "add",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/t",
                    "REG_EXPAND_SZ",
                    "/d",
                    "C:/Program Files/Git/cmd",
                    "/f",
                ]
            )
        );
        assert_eq!(
            write.undo,
            Some(Undo::Run {
                command: Command::new("reg", ["delete", "HKCU\\Environment", "/v", "Path", "/f"]),
            })
        );
    }

    #[test]
    fn windows_repair_refuses_when_the_directory_is_already_on_the_user_path() {
        let plan = plan(
            &Goal::Repair {
                tool: "git".into(),
                playbook: "off-path".into(),
            },
            &windows_registry(),
            &playbooks(),
            &machine(vec![windows_off_path_git()]),
            // 注册表里的 PATH 不区分大小写，比较也要忽略大小写。
            &windows_context(Some("c:/program files/git/CMD;D:\\Tools")),
        );

        assert_eq!(
            plan,
            Err(PlanError::AlreadyInUserPath(
                "C:/Program Files/Git/cmd".into()
            ))
        );
    }

    #[test]
    fn linux_shadow_repair_fronts_the_system_package_copy() {
        // 快照把 apt / dnf 装的记成「系统包管理器」，manifest 里是 APT；
        // 找被遮住的那份要按快照标签找，否则 Linux 上的阴影永远修不了。
        let system = "/usr/bin/git";
        let official = "/usr/local/git/bin/git";
        let git = ToolSnapshot {
            id: "git".into(),
            name: "Git".into(),
            name_en: "Git".into(),
            category: Category::Tool,
            version: Some("2.43.0".into()),
            resolved_path: Some(official.into()),
            real_path: Some(official.into()),
            manager: Some("官方安装包".into()),
            on_path: true,
            health: Health::Warning,
            shadowed_by: Some(format!("{official}（官方安装包，遮住 APT 的 2.43.0）")),
            note: None,
            candidates: vec![
                Candidate {
                    path: official.into(),
                    real_path: official.into(),
                    manager: "官方安装包".into(),
                    version: Some("2.47.1".into()),
                    on_path: true,
                    probe_error: None,
                },
                Candidate {
                    path: system.into(),
                    real_path: system.into(),
                    manager: "系统包管理器".into(),
                    version: Some("2.43.0".into()),
                    on_path: true,
                    probe_error: None,
                },
            ],
        };

        let plan = plan(
            &Goal::Repair {
                tool: "git".into(),
                playbook: "shadowed-binary".into(),
            },
            &linux_registry(),
            &playbooks(),
            &machine(vec![git]),
            &context_with_rc(None),
        )
        .unwrap();

        assert_eq!(ids(&plan), ["path-git"]);
        assert_eq!(
            plan.steps[0].step.files[0].contents,
            "export PATH=\"/usr/bin:$PATH\"\n"
        );
    }

    #[test]
    fn winget_rust_verifies_by_compiling_without_a_linker() {
        // Windows 上没有 MSVC 链接器也要能真验证：编译到元数据，不链接。
        let install_plan = plan(
            &Goal::Install {
                tool: "rust".into(),
                version: None,
            },
            &windows_registry(),
            &playbooks(),
            &absent(),
            &context(),
        )
        .unwrap();

        assert_eq!(ids(&install_plan), ["install-rust", "verify-compile"]);
        let verify = &install_plan.steps[1].step;
        assert_eq!(
            verify.command,
            Command::new(
                "rustc",
                [
                    "--edition",
                    "2021",
                    "--emit=metadata",
                    "-o",
                    "/tmp/envpilot-verify/hello.rmeta",
                    "/tmp/envpilot-verify/hello.rs",
                ]
            )
        );
        assert_eq!(verify.risk, RiskLevel::ReadOnly);
        assert_eq!(verify.files.len(), 1);
        assert_eq!(
            verify.files[0].path,
            PathBuf::from("/tmp/envpilot-verify/hello.rs")
        );
        assert!(verify.files[0].contents.contains("fn main()"));
    }

    #[test]
    fn a_winget_service_step_is_elevated_and_its_undo_too() {
        // 仓库里还没有 Windows 的数据库清单（安装器参数与服务名没核实），
        // 这条用例用一份手写的 manifest 把「服务步必须提权」钉住。
        use envpilot_knowledge::manifest::{
            Check, Detect, Expect, Install, Parse, Service, Stream, Verify,
        };

        let manifest = Manifest {
            id: "mysql".into(),
            name: "MySQL".into(),
            name_en: "MySQL".into(),
            category: envpilot_knowledge::Category::Database,
            summary: "手写用例".into(),
            summary_en: "hand-written case".into(),
            detect: Detect {
                binaries: vec!["mysql".into()],
                search_dirs: Vec::new(),
                probe: Command::new("{binary}", ["--version"]),
                stream: Stream::Stdout,
                parse: Parse {
                    pattern: r"mysql  Ver (?P<version>[0-9.]+)".into(),
                    group: "version".into(),
                },
            },
            install: Install {
                manager: Manager::Winget,
                argv: Command::new(
                    "winget",
                    ["install", "--id", "{formula}", "--silent"],
                ),
                versions: vec![InstallVersion {
                    version: "latest".into(),
                    formula: "Oracle.MySQL".into(),
                    keg_only: false,
                    bin_dir: None,
                    service: Some("MySQL80".into()),
                    binaries: Vec::new(),
                    env: Vec::new(),
                }],
                service: Some(Service {
                    start: Command::new("sc", ["start", "{service}"]),
                    stop: Command::new("sc", ["stop", "{service}"]),
                }),
            },
            verify: Verify {
                checks: vec![Check {
                    id: "select-one".into(),
                    argv: Command::new("mysql", ["-e", "SELECT 1"]),
                    files: Vec::new(),
                    expect: Expect {
                        exit_code: Some(0),
                        stdout_contains: Some("1".into()),
                        stdout_regex: None,
                    },
                }],
            },
            uninstall: Command::new("winget", ["uninstall", "--id", "{formula}", "--silent"]),
        };

        let install_plan = plan_install_system(&manifest, None, &absent(), &context()).unwrap();

        assert_eq!(
            ids(&install_plan),
            ["install-mysql", "start-service", "verify-select-one"]
        );
        // winget 自己给安装器提权；`sc` 不会，所以只有服务步走提权助手。
        assert!(!install_plan.steps[0].step.elevated);
        let start = &install_plan.steps[1].step;
        assert!(start.elevated);
        assert_eq!(start.command, Command::new("sc", ["start", "MySQL80"]));
        assert_eq!(
            start.undo,
            Some(Undo::RunElevated {
                command: Command::new("sc", ["stop", "MySQL80"])
            })
        );
        assert!(
            start.scope.contains("系统授权"),
            "影响范围要说清会弹授权：{}",
            start.scope
        );
    }

    fn linux_registry() -> Registry {
        Registry::load_for(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests"),
            Platform::Linux,
        )
        .expect("Linux manifest 必须能加载")
    }

    fn linux_dnf_registry() -> Registry {
        Registry::load_for_manager(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests"),
            Platform::Linux,
            Some(Manager::Dnf),
        )
        .expect("Linux dnf manifest 必须能加载")
    }

    #[test]
    fn dnf_install_uses_the_dnf_manifest() {
        let plan = plan(
            &Goal::Install {
                tool: "git".into(),
                version: None,
            },
            &linux_dnf_registry(),
            &playbooks(),
            &absent(),
            &context(),
        )
        .unwrap();

        assert_eq!(
            plan.steps[0].step.command,
            Command::new("pkexec", ["dnf", "install", "-y", "git"])
        );
        assert_eq!(plan.steps[0].step.risk, RiskLevel::SystemWrite);
    }

    #[test]
    fn apt_install_plans_a_system_write_and_a_real_verification() {
        let plan = plan(
            &Goal::Install {
                tool: "git".into(),
                version: None,
            },
            &linux_registry(),
            &playbooks(),
            &absent(),
            &context(),
        )
        .unwrap();

        assert_eq!(
            ids(&plan),
            ["install-git", "verify-init-repo", "verify-read-status"]
        );
        let install = &plan.steps[0].step;
        assert_eq!(
            install.command,
            Command::new("pkexec", ["apt-get", "install", "-y", "git"])
        );
        assert_eq!(install.risk, RiskLevel::SystemWrite);
        assert!(install.scope.contains("系统授权"), "{}", install.scope);
        // 验证跑真命令，不是只打印版本。
        assert_eq!(
            plan.steps[1].step.command,
            Command::new("git", ["init", "/tmp/envpilot-verify/repo"])
        );
        assert_eq!(plan.steps[1].step.risk, RiskLevel::ReadOnly);
    }

    #[test]
    fn apt_uninstall_is_destructive_and_needs_confirmation() {
        let git = ToolSnapshot {
            id: "git".into(),
            name: "Git".into(),
            name_en: "Git".into(),
            category: Category::Tool,
            version: Some("2.43.0".into()),
            resolved_path: Some("/usr/bin/git".into()),
            real_path: Some("/usr/bin/git".into()),
            manager: Some("系统包管理器".into()),
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        };

        let plan = plan(
            &Goal::Uninstall { tool: "git".into() },
            &linux_registry(),
            &playbooks(),
            &machine(vec![git]),
            &context(),
        )
        .unwrap();

        assert_eq!(ids(&plan), ["uninstall-git"]);
        let step = &plan.steps[0].step;
        assert_eq!(
            step.command,
            Command::new("pkexec", ["apt-get", "remove", "-y", "git"])
        );
        assert_eq!(step.risk, RiskLevel::Destructive);
        assert!(step.risk.needs_confirmation());
    }

    #[test]
    fn winget_install_and_uninstall_use_the_windows_manifest() {
        let registry = Registry::load_for_manager(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests"),
            Platform::Windows,
            Some(Manager::Winget),
        )
        .expect("Windows manifest 必须能加载");

        let install_plan = plan(
            &Goal::Install {
                tool: "git".into(),
                version: None,
            },
            &registry,
            &playbooks(),
            &absent(),
            &context(),
        )
        .unwrap();
        assert_eq!(
            install_plan.steps[0].step.command,
            Command::new(
                "winget",
                [
                    "install",
                    "--id",
                    "Git.Git",
                    "--silent",
                    "--accept-package-agreements",
                    "--accept-source-agreements"
                ]
            )
        );
        assert_eq!(install_plan.steps[0].step.risk, RiskLevel::SystemWrite);
        assert!(
            install_plan.steps[0].step.scope.contains("winget"),
            "{}",
            install_plan.steps[0].step.scope
        );

        let git = ToolSnapshot {
            id: "git".into(),
            name: "Git".into(),
            name_en: "Git".into(),
            category: Category::Tool,
            version: Some("2.47.0".into()),
            resolved_path: Some(r"C:\Program Files\Git\cmd\git.exe".into()),
            real_path: Some(r"C:\Program Files\Git\cmd\git.exe".into()),
            manager: Some("winget".into()),
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        };
        let uninstall = plan(
            &Goal::Uninstall { tool: "git".into() },
            &registry,
            &playbooks(),
            &machine(vec![git]),
            &context(),
        )
        .unwrap();
        assert_eq!(
            uninstall.steps[0].step.command,
            Command::new("winget", ["uninstall", "--id", "Git.Git", "--silent"])
        );
        assert_eq!(uninstall.steps[0].step.risk, RiskLevel::Destructive);
    }

    #[test]
    fn a_tool_installed_by_another_manager_is_not_uninstalled() {
        // winget 清单里的 node，实际是 nvm 装的：winget uninstall 删不到它。
        let registry = Registry::load_for_manager(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests"),
            Platform::Windows,
            Some(Manager::Winget),
        )
        .expect("Windows manifest 必须能加载");
        let node = ToolSnapshot {
            id: "node".into(),
            name: "Node.js".into(),
            name_en: "Node.js".into(),
            category: Category::Language,
            version: Some("22.9.0".into()),
            resolved_path: Some(r"C:\Users\me\AppData\Roaming\nvm\node.exe".into()),
            real_path: Some(r"C:\Users\me\AppData\Roaming\nvm\node.exe".into()),
            manager: Some("nvm".into()),
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        };

        assert_eq!(
            plan(
                &Goal::Uninstall {
                    tool: "node".into()
                },
                &registry,
                &playbooks(),
                &machine(vec![node]),
                &context(),
            ),
            Err(PlanError::NotManagedByManager {
                tool: "node".into(),
                expected: "winget".into(),
                manager: "nvm".into(),
            })
        );
    }

    #[test]
    fn a_system_install_without_pkexec_is_refused_before_any_step() {
        let mut ctx = context();
        ctx.available_programs = vec!["apt-get".into()];

        let err = plan(
            &Goal::Install {
                tool: "git".into(),
                version: None,
            },
            &linux_registry(),
            &playbooks(),
            &absent(),
            &ctx,
        )
        .unwrap_err();

        assert!(
            matches!(&err, PlanError::MissingProgram { program, .. } if program == "pkexec"),
            "{err}"
        );
    }

    #[test]
    fn apt_redis_install_starts_the_service_before_verifying() {
        let plan = plan(
            &Goal::Install {
                tool: "redis".into(),
                version: None,
            },
            &linux_registry(),
            &playbooks(),
            &absent(),
            &context(),
        )
        .unwrap();

        assert_eq!(
            ids(&plan),
            ["install-redis", "start-service", "verify-ping"]
        );
        assert_eq!(
            plan.steps[1].step.command,
            Command::new("pkexec", ["systemctl", "start", "redis-server"])
        );
        assert_eq!(plan.steps[1].step.risk, RiskLevel::SystemWrite);
        // 服务刚起来可能还没监听：只读验证带重试。
        assert!(plan.steps[2].step.retry.is_some());
    }

    #[test]
    fn apt_redis_uninstall_stops_the_service_first() {
        let redis = ToolSnapshot {
            id: "redis".into(),
            name: "Redis".into(),
            name_en: "Redis".into(),
            category: Category::Database,
            version: Some("7.0.15".into()),
            resolved_path: Some("/usr/bin/redis-server".into()),
            real_path: Some("/usr/bin/redis-server".into()),
            manager: Some("系统包管理器".into()),
            on_path: true,
            health: Health::Ok,
            shadowed_by: None,
            note: None,
            candidates: Vec::new(),
        };

        let plan = plan(
            &Goal::Uninstall {
                tool: "redis".into(),
            },
            &linux_registry(),
            &playbooks(),
            &machine(vec![redis]),
            &context(),
        )
        .unwrap();

        assert_eq!(
            ids(&plan),
            ["stop-service-redis-server", "uninstall-redis"]
        );
        assert_eq!(
            plan.steps[0].step.command,
            Command::new("pkexec", ["systemctl", "stop", "redis-server"])
        );
        assert_eq!(plan.steps[0].step.risk, RiskLevel::SystemWrite);
        assert_eq!(plan.steps[1].step.risk, RiskLevel::Destructive);
    }

    #[test]
    fn a_missing_shell_rc_is_created_and_removed_on_rollback() {
        let plan = plan(
            &Goal::Repair {
                tool: "mysql".into(),
                playbook: "off-path".into(),
            },
            &registry(),
            &playbooks(),
            &machine(vec![off_path()]),
            &context_with_rc(None),
        )
        .unwrap();

        let step = &plan.steps[0].step;
        assert_eq!(
            step.files[0].contents,
            "export PATH=\"/usr/local/mysql/bin:$PATH\"\n"
        );
        assert_eq!(
            step.undo,
            Some(Undo::RestoreFile {
                path: "/Users/student/.zshrc".into(),
                previous: None,
            })
        );
    }

    #[test]
    fn a_line_that_is_already_there_is_not_appended_twice() {
        assert_eq!(
            plan(
                &Goal::Repair {
                    tool: "mysql".into(),
                    playbook: "mysql-off-path".into(),
                },
                &registry(),
                &playbooks(),
                &machine(vec![off_path()]),
                &context_with_rc(Some("export PATH=\"/usr/local/mysql/bin:$PATH\"\n")),
            ),
            Err(PlanError::AlreadyInShellRc("/Users/student/.zshrc".into()))
        );
    }

    #[test]
    fn an_unknown_shell_is_not_repaired() {
        assert_eq!(
            plan(
                &Goal::Repair {
                    tool: "mysql".into(),
                    playbook: "mysql-off-path".into(),
                },
                &registry(),
                &playbooks(),
                &machine(vec![off_path()]),
                &context(),
            ),
            Err(PlanError::NoShellRc)
        );
    }

    #[test]
    fn repair_needs_a_playbook_that_declares_one_and_still_applies() {
        let repair = |tool: &str, playbook: &str, tools: Vec<ToolSnapshot>| {
            plan(
                &Goal::Repair {
                    tool: tool.into(),
                    playbook: playbook.into(),
                },
                &registry(),
                &playbooks(),
                &machine(tools),
                &context_with_rc(None),
            )
        };

        assert_eq!(
            repair("mysql", "made-up", vec![off_path()]),
            Err(PlanError::UnknownPlaybook("made-up".into()))
        );
        assert_eq!(
            repair("git", "mysql-off-path", Vec::new()),
            Err(PlanError::PlaybookNotForTool {
                playbook: "mysql-off-path".into(),
                owner: "mysql".into(),
                tool: "git".into(),
            })
        );
        assert_eq!(
            repair("mysql", "mysql-off-path", Vec::new()),
            Err(PlanError::NotInstalled("mysql".into()))
        );
        // 症状已经没了：按快照重新出计划时直接拒绝，不做多余的改动。
        assert_eq!(
            repair(
                "mysql",
                "mysql-off-path",
                vec![installed(MYSQL_9_7, "9.7.4.1")]
            ),
            Err(PlanError::SymptomNotPresent {
                tool: "mysql".into(),
                playbook: "mysql-off-path".into(),
            })
        );

        let mut broken = installed(MYSQL_9_7, "9.7.4.1");
        broken.health = Health::Error;
        assert_eq!(
            repair("mysql", "probe-failed", vec![broken]),
            Err(PlanError::NoAutomaticRepair("probe-failed".into()))
        );
    }

    #[test]
    fn conditions_are_checked_against_the_snapshot() {
        let empty = absent();
        let present = machine(vec![installed(MYSQL_9_7, "9.7.4.1")]);
        assert!(Condition::Present {
            tool: "mysql".into()
        }
        .holds(&present));
        assert!(!Condition::Present {
            tool: "mysql".into()
        }
        .holds(&empty));
        assert!(Condition::Absent {
            tool: "mysql".into()
        }
        .holds(&empty));
        assert!(!Condition::Absent {
            tool: "mysql".into()
        }
        .holds(&present));
        assert!(Condition::CommandSucceeds.holds(&empty));
    }
}
