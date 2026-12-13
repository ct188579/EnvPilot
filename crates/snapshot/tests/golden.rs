//! 解析器 golden fixtures：有真实命令输出的 manifest 拿它回放版本解析。
//!
//! fixture 是从真机采下来的原始字节（`<case>.stdout.txt` / `<case>.stderr.txt`），
//! 旁边放一份期望版本（`<case>.json`）。采集命令写在文件名的 label 里。
//! 没装过的软件采不到输出，也就不必有 fixture：它的解析正则尚未回放，
//! 解析失败时快照会如实报「无法从探测输出里解析版本」。

use std::{
    fs,
    path::{Path, PathBuf},
};

use envpilot_knowledge::{Platform, Registry};
use envpilot_os::CommandOutput;
use envpilot_snapshot::parse::parse_version;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    version: Option<String>,
    #[serde(default)]
    exit_code: Option<i32>,
}

fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn read_stream(dir: &Path, stem: &str, stream: &str) -> String {
    fs::read_to_string(dir.join(format!("{stem}.{stream}.txt"))).unwrap_or_default()
}

fn cases(dir: &Path) -> Vec<(String, Expected)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap_or_else(|err| panic!("读不到 {}：{err}", dir.display())) {
        let path = entry.expect("fixture 目录项").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("fixture 文件名必须是 UTF-8")
            .to_string();
        let expected: Expected =
            serde_json::from_str(&fs::read_to_string(&path).expect("读 fixture"))
                .expect("fixture 期望值必须是 JSON");
        found.push((stem, expected));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// fixture 是 macOS 上抓的真实输出：清单也固定用 macOS 的，与 CI 跑在哪个系统无关。
fn registry() -> Registry {
    Registry::embedded_for(Platform::Macos, None).expect("内嵌 manifest 必须能加载")
}

#[test]
fn every_fixture_directory_belongs_to_a_manifest_and_has_cases() {
    let registry = registry();
    let known: Vec<&str> = registry
        .manifests()
        .map(|manifest| manifest.id.as_str())
        .collect();
    let root = fixtures_root();
    for entry in fs::read_dir(&root).unwrap_or_else(|err| panic!("读不到 {}：{err}", root.display())) {
        let path = entry.expect("fixture 目录项").path();
        if !path.is_dir() {
            continue;
        }
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("fixture 目录名必须是 UTF-8");
        assert!(known.contains(&id), "fixtures/{id} 没有对应的 manifest");
        assert!(
            !cases(&path).is_empty(),
            "fixtures/{id} 至少要有一条真实命令输出的 fixture"
        );
    }
}

#[test]
fn parsers_match_real_command_output() {
    let registry = registry();
    for manifest in registry.manifests() {
        let dir = fixtures_root().join(&manifest.id);
        if !dir.is_dir() {
            continue;
        }
        for (stem, expected) in cases(&dir) {
            let output = CommandOutput {
                exit_code: expected.exit_code.or(Some(0)),
                stdout: read_stream(&dir, &stem, "stdout"),
                stderr: read_stream(&dir, &stem, "stderr"),
            };
            assert_eq!(
                parse_version(manifest, &output),
                expected.version,
                "{} / {stem}",
                manifest.id
            );
        }
    }
}
