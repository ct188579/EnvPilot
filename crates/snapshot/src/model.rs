use std::path::PathBuf;

use envpilot_knowledge::Category;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    Ok,
    Warning,
    Error,
    Absent,
}

/// PATH 或 search_dirs 里找到的一条同名二进制。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub path: PathBuf,
    /// 这条路径跟随符号链接后的真实文件；包管理器归属按它判断。
    pub real_path: PathBuf,
    pub manager: String,
    pub version: Option<String>,
    pub on_path: bool,
    /// 版本探测跑不起来或跑失败时的原因。
    pub probe_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSnapshot {
    pub id: String,
    pub name: String,
    /// 英文名，来自 manifest；前端按当前语言选择。
    pub name_en: String,
    pub category: Category,
    pub version: Option<String>,
    /// 真实解析路径：判断能不能用看它。
    pub resolved_path: Option<PathBuf>,
    /// 解析路径跟随符号链接后的真实文件；切版本时用它认出现在生效的是哪个 formula。
    pub real_path: Option<PathBuf>,
    pub manager: Option<String>,
    pub on_path: bool,
    pub health: Health,
    /// 阴影：包管理器装的那份被 PATH 里更靠前的同名二进制遮住时，这里写被谁遮住。
    pub shadowed_by: Option<String>,
    pub note: Option<String>,
    /// 全部候选，按 PATH 顺序；阴影判断和修复计划都从这里出发。
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub os_version: Option<String>,
    pub arch: String,
    pub cpu: Option<String>,
    pub gpu: Option<String>,
    pub memory_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    pub disk_free_bytes: Option<u64>,
    /// Intel 与 Apple Silicon 的前缀不同（`/usr/local` vs `/opt/homebrew`），快照必须区分。
    pub homebrew_prefix: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub system: SystemInfo,
    pub tools: Vec<ToolSnapshot>,
}
