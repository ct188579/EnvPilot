//! 用真实适配器扫一遍本机，打印快照 JSON。
//!
//! `cargo run -p envpilot-snapshot --example scan`

use envpilot_knowledge::Registry;
use envpilot_os::RealOs;
use envpilot_snapshot::scan;

fn main() {
    let registry = Registry::embedded().expect("manifest 必须能加载");
    let snapshot = scan(&RealOs, &registry);
    println!(
        "{}",
        serde_json::to_string_pretty(&snapshot).expect("快照必须能序列化")
    );
}
