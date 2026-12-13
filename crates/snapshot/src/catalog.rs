//! 软件市场要展示的目录：manifest 的静态信息 + 这次扫描的安装状态。
//!
//! 前端不持有任何软件数据；技术栈与 AI 工具目录同样来自仓库里人工维护的文件。

use envpilot_knowledge::{homebrew_formula, AiTool, Category, Dependency, Manager, Registry, Stack};
use serde::Serialize;

use crate::model::{Health, Snapshot};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub name_en: String,
    pub category: Category,
    pub summary: String,
    pub summary_en: String,
    /// 安装这个软件用的包管理器。
    pub manager: &'static str,
    /// 这次扫描里实际解析到的来源；未安装时为 None。
    pub installed_manager: Option<String>,
    /// manifest 里提供的版本，来自人工核对的 formula。
    pub versions: Vec<String>,
    pub installed_version: Option<String>,
    /// manifest 里现在生效的版本：PATH 上解析到的真实文件就来自它的 formula。
    /// 装了但不在 PATH、或者不是 Homebrew 装的，都为 None。
    pub active_version: Option<String>,
    /// 能不能卸载：Homebrew 要看真实文件落在哪个 formula 下；
    /// apt / dnf / winget 只要这份二进制确实是它装的（来源标签对得上）。
    /// 系统自带、官方安装包、nvm 装的不由 EnvPilot 卸。
    pub removable: bool,
    /// 能不能切版本：只有 Homebrew 保留多版本；apt / dnf / winget 只有一个生效版本。
    pub switchable: bool,
    pub health: Health,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub software: Vec<CatalogItem>,
    pub stacks: Vec<Stack>,
    /// 技术栈引用的项目依赖；只展示和复制声明，EnvPilot 不安装。
    pub dependencies: Vec<Dependency>,
    pub ai_tools: Vec<AiTool>,
}

/// 把注册表和快照拼成目录；没装的软件 health 是 `absent`，前端显示「未安装」。
pub fn catalog(registry: &Registry, snapshot: &Snapshot) -> Catalog {
    let brew_prefix = snapshot.system.homebrew_prefix.as_deref();
    let software = registry
        .manifests()
        .map(|manifest| {
            let tool = snapshot.tools.iter().find(|tool| tool.id == manifest.id);
            let formula = tool
                .and_then(|tool| tool.real_path.as_deref())
                .zip(brew_prefix)
                .and_then(|(real, prefix)| homebrew_formula(real, prefix));
            let active_version = tool
                .filter(|tool| tool.on_path)
                .and(formula.as_deref())
                .and_then(|formula| {
                    manifest
                        .install
                        .versions
                        .iter()
                        .find(|entry| entry.formula == formula)
                })
                .map(|entry| entry.version.clone());
            let removable = match manifest.install.manager {
                Manager::Homebrew => formula.is_some(),
                manager => tool.is_some_and(|tool| {
                    tool.health != Health::Absent
                        && tool.manager.as_deref() == Some(manager.snapshot_label())
                }),
            };
            CatalogItem {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                name_en: manifest.name_en.clone(),
                category: manifest.category,
                summary: manifest.summary.clone(),
                summary_en: manifest.summary_en.clone(),
                manager: manifest.install.manager.label(),
                versions: manifest
                    .install
                    .versions
                    .iter()
                    .map(|entry| entry.version.clone())
                    .collect(),
                installed_version: tool.and_then(|tool| tool.version.clone()),
                installed_manager: tool.and_then(|tool| tool.manager.clone()),
                active_version,
                removable,
                switchable: manifest.install.manager.can_switch_versions(),
                health: tool.map_or(Health::Absent, |tool| tool.health),
            }
        })
        .collect();

    Catalog {
        software,
        stacks: registry.stacks().stacks.clone(),
        dependencies: registry.dependencies().dependencies.clone(),
        ai_tools: registry.ai_tools().tools.clone(),
    }
}
