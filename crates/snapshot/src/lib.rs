//! Model 层：一次扫描得到的规范化环境状态（快照）。
//!
//! 每个工具记录 版本 / 真实解析路径 / 所属包管理器 / 是否在 PATH 生效 / 健康状态。
//! 判断「能不能用」看解析路径，不看是否安装。

pub mod ai;
mod catalog;
mod detect;
mod health;
pub mod model;
pub mod parse;
pub mod platform;

pub use catalog::{catalog, Catalog, CatalogItem};
pub use detect::scan;
pub use health::{health_score, HealthScore};
pub use model::{Candidate, Health, Snapshot, SystemInfo, ToolSnapshot};
