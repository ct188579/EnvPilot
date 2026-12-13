use envpilot_os::Command;
use serde::{Deserialize, Serialize};

/// 软件分类，与前端 `ToolCategory` 对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Language,
    Database,
    Tool,
    Ai,
}

/// 版本探测的输出在哪条流上。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Stdout,
    Stderr,
    /// stdout 为空时退回 stderr。
    Any,
}

/// 单个软件的声明式定义：平台、版本、安装器、验证方式。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    /// 英文名；前端按当前语言选择展示哪一个。
    pub name_en: String,
    pub category: Category,
    pub summary: String,
    /// 英文简介。
    pub summary_en: String,
    pub detect: Detect,
    pub install: Install,
    pub verify: Verify,
    pub uninstall: Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detect {
    /// 按顺序在 PATH 里找的名字；第一个命中的就是快照里的解析路径。
    pub binaries: Vec<String>,
    /// PATH 之外也要找的目录，用来发现「装了但不在 PATH」。
    #[serde(default)]
    pub search_dirs: Vec<String>,
    /// program 必须是 `{binary}`：版本探测只跑解析出来的那条二进制。
    pub probe: Command,
    pub stream: Stream,
    pub parse: Parse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parse {
    pub pattern: String,
    #[serde(default = "default_group")]
    pub group: String,
}

fn default_group() -> String {
    "version".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Manager {
    Homebrew,
    Apt,
    Dnf,
    Winget,
}

impl Manager {
    /// 快照里显示的包管理器名字，也是阴影判断里「目标管理器」的取值。
    pub fn label(self) -> &'static str {
        match self {
            Manager::Homebrew => "Homebrew",
            Manager::Apt => "APT",
            Manager::Dnf => "DNF",
            Manager::Winget => "winget",
        }
    }

    /// 这个包管理器能不能同时留多个版本、并在它们之间切换。
    /// Homebrew 用 `Cellar` 与链接保留旧版本；apt / dnf / winget 只有一个生效版本。
    pub fn can_switch_versions(self) -> bool {
        matches!(self, Manager::Homebrew)
    }

    /// 快照里「这个包管理器装的」会被记成哪个来源标签。
    /// 路径规则分不出 apt 与 dnf，所以两者统一记「系统包管理器」；阴影判定要用这个标签。
    pub fn snapshot_label(self) -> &'static str {
        match self {
            Manager::Homebrew => "Homebrew",
            Manager::Apt | Manager::Dnf => "系统包管理器",
            Manager::Winget => "winget",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    pub manager: Manager,
    pub argv: Command,
    pub versions: Vec<InstallVersion>,
    /// 装完要起的后台服务；不起服务 verify 就过不了，所以由 manifest 显式声明。
    #[serde(default)]
    pub service: Option<Service>,
}

/// 后台服务的启停命令；两条都必须引用 `{formula}`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub start: Command,
    pub stop: Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallVersion {
    pub version: String,
    pub formula: String,
    #[serde(default)]
    pub keg_only: bool,
    /// 要让这个版本在 PATH 里生效就得加入的目录；keg-only 必填。
    #[serde(default)]
    pub bin_dir: Option<String>,
    /// 装完后要启动的系统服务名（`systemctl start <service>`）；Homebrew 不用。
    #[serde(default)]
    pub service: Option<String>,
    /// 装完后 PATH 里应能解析到的可执行名；缺省沿用 `detect.binaries`。
    #[serde(default)]
    pub binaries: Vec<String>,
    #[serde(default)]
    pub env: Vec<EnvVar>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verify {
    pub checks: Vec<Check>,
}

/// 一条真验证：按顺序执行，共用同一个临时目录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: String,
    pub argv: Command,
    /// 执行前写进临时目录的文件。
    #[serde(default)]
    pub files: Vec<CheckFile>,
    pub expect: Expect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckFile {
    pub name: String,
    pub contents: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stdout_contains: Option<String>,
    #[serde(default)]
    pub stdout_regex: Option<String>,
}
