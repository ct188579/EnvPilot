use std::{env, fs, path::PathBuf};

/// 把仓库根的 `playbooks/` 编进二进制：症状 → 原因 → 修复 的条目由人工审核。
fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dir = manifest_dir.join("../../playbooks");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("读不到 playbooks 目录 {}：{err}", dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();

    let mut playbooks = String::new();
    for path in paths {
        println!("cargo:rerun-if-changed={}", path.display());
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("playbook 文件名必须是 UTF-8");
        let content = fs::read_to_string(&path).expect("playbook 必须是 UTF-8");
        playbooks.push_str(&format!("    ({stem:?}, r####\"{content}\"####),\n"));
    }

    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("embedded_playbooks.rs");
    fs::write(
        &out,
        format!("pub const EMBEDDED_PLAYBOOKS: &[(&str, &str)] = &[\n{playbooks}];\n"),
    )
    .expect("写 embedded_playbooks.rs");
}
