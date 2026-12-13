//! Knowledge 层：`manifests/` 的 schema、注册表与校验。
//!
//! 下载地址、版本、哈希、命令都来自仓库里人工审核过的 manifest，
//! 模型和执行引擎都不允许自己生成这些内容。

pub mod catalog;
pub mod managers;
pub mod manifest;
pub mod placeholder;
pub mod platform;
mod error;
mod registry;
pub mod validate;

pub use catalog::{
    AiTool, AiTools, Dependency, Dependencies, Ecosystem, Stack, Stacks,
};
pub use error::KnowledgeError;
pub use managers::{homebrew_formula, ManagerRule, ManagerRules, UNKNOWN_MANAGER};
pub use manifest::{
    Category, Check, CheckFile, Detect, EnvVar, Expect, Install, InstallVersion, Manager, Manifest,
    Parse, Service, Stream, Verify,
};
pub use platform::Platform;
pub use registry::Registry;
