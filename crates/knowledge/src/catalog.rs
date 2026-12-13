//! 仓库里人工维护的目录数据：技术栈、技术栈里的项目依赖，以及 AI 编程工具官网。
//!
//! 它们不是软件 manifest：技术栈只引用 manifest id，项目依赖只给声明片段和官网入口。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stacks {
    #[serde(default, rename = "stack")]
    pub stacks: Vec<Stack>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all(serialize = "camelCase", deserialize = "snake_case"),
    deny_unknown_fields
)]
pub struct Stack {
    pub id: String,
    pub name: String,
    pub name_en: String,
    pub description: String,
    pub description_en: String,
    /// 这套组合要装的软件，填 manifest id；安装仍然按单个软件走 manifest。
    pub tools: Vec<String>,
    /// 项目里要加的第三方依赖，填 `_dependencies.toml` 里的 id；EnvPilot 不安装这些。
    #[serde(default)]
    pub dependencies: Vec<String>,
}

/// 项目依赖所在的包生态；决定安装命令怎么写，也决定前端显示哪个标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ecosystem {
    Maven,
    Gradle,
    Npm,
    Pnpm,
    Yarn,
    Pip,
    Uv,
    Cargo,
    Go,
    Composer,
    Bundler,
    Nuget,
    Pub,
}

impl Ecosystem {
    /// 前端标签用的稳定标识，和 manifest id 一样只由小写字母和连字符组成。
    pub fn id(self) -> &'static str {
        match self {
            Ecosystem::Maven => "maven",
            Ecosystem::Gradle => "gradle",
            Ecosystem::Npm => "npm",
            Ecosystem::Pnpm => "pnpm",
            Ecosystem::Yarn => "yarn",
            Ecosystem::Pip => "pip",
            Ecosystem::Uv => "uv",
            Ecosystem::Cargo => "cargo",
            Ecosystem::Go => "go",
            Ecosystem::Composer => "composer",
            Ecosystem::Bundler => "bundler",
            Ecosystem::Nuget => "nuget",
            Ecosystem::Pub => "pub",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependencies {
    #[serde(default, rename = "dependency")]
    pub dependencies: Vec<Dependency>,
}

/// 项目依赖：只在项目里声明，不由 EnvPilot 安装。片段和官网地址都由仓库人工维护。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all(serialize = "camelCase", deserialize = "snake_case"),
    deny_unknown_fields
)]
pub struct Dependency {
    pub id: String,
    pub name: String,
    pub name_en: String,
    pub ecosystem: Ecosystem,
    /// 官网或依赖文档地址，人工核对过。
    pub url: String,
    /// 复制到项目里的声明片段；内容原样展示，不经过模型。
    pub snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_en: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AiTools {
    #[serde(default, rename = "tool")]
    pub tools: Vec<AiTool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all(serialize = "camelCase", deserialize = "snake_case"),
    deny_unknown_fields
)]
pub struct AiTool {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub vendor_en: String,
    /// 形态：IDE / 终端 / 插件 / 办公 Agent。
    pub kind: String,
    pub kind_en: String,
    pub description: String,
    pub description_en: String,
    /// 官网地址，人工核对过；EnvPilot 不代为下载安装。
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_en: Option<String>,
}
