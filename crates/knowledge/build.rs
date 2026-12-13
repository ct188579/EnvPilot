use std::{env, fs, path::PathBuf};

/// 把仓库根的 `manifests/` 编进二进制，桌面端不依赖运行时工作目录。
///
/// 布局约定：根目录是 macOS 的软件清单，`linux/` 与 `windows/` 放对应平台的同名软件；
/// 技术栈、项目依赖、AI 工具与包管理器规则跨平台共享。平台目录里可以再放一份
/// `_managers.toml` 覆盖根目录的规则。
fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dir = manifest_dir.join("../../manifests");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut manifests = String::new();
    let mut managers = None;
    let mut stacks = None;
    let mut dependencies = None;
    let mut ai_tools = None;
    let mut linux_managers = None;
    let mut windows_managers = None;

    // 根目录：macOS 软件 + 跨平台目录文件。
    for path in toml_files(&dir, false) {
        println!("cargo:rerun-if-changed={}", path.display());
        let stem = stem_of(&path);
        let content = fs::read_to_string(&path).expect("manifest 必须是 UTF-8");
        match stem.as_str() {
            "_managers" => managers = Some(content),
            "_stacks" => stacks = Some(content),
            "_dependencies" => dependencies = Some(content),
            "_ai-tools" => ai_tools = Some(content),
            other if !other.starts_with('_') => {
                manifests.push_str(&entry(other, &content, "macos", None));
            }
            _ => {}
        }
    }

    // 平台目录：共享的包管理器规则放在平台根，软件按包管理器分目录。
    for (platform, managers, slot) in [
        ("linux", &["apt", "dnf"][..], &mut linux_managers),
        ("windows", &["winget"][..], &mut windows_managers),
    ] {
        let platform_dir = dir.join(platform);
        if !platform_dir.is_dir() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", platform_dir.display());
        for path in toml_files(&platform_dir, false) {
            println!("cargo:rerun-if-changed={}", path.display());
            if stem_of(&path) == "_managers" {
                *slot = Some(fs::read_to_string(&path).expect("manifest 必须是 UTF-8"));
            }
        }
        for manager in managers {
            let manager_dir = platform_dir.join(manager);
            if !manager_dir.is_dir() {
                continue;
            }
            println!("cargo:rerun-if-changed={}", manager_dir.display());
            for path in toml_files(&manager_dir, false) {
                println!("cargo:rerun-if-changed={}", path.display());
                let stem = stem_of(&path);
                if stem.starts_with('_') {
                    continue;
                }
                let content = fs::read_to_string(&path).expect("manifest 必须是 UTF-8");
                manifests.push_str(&entry(&stem, &content, platform, Some(manager)));
            }
        }
    }

    let managers = managers.expect("manifests/_managers.toml 缺失");
    let stacks = stacks.expect("manifests/_stacks.toml 缺失");
    let dependencies = dependencies.expect("manifests/_dependencies.toml 缺失");
    let ai_tools = ai_tools.expect("manifests/_ai-tools.toml 缺失");
    let linux_managers = optional_const(linux_managers);
    let windows_managers = optional_const(windows_managers);

    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("embedded.rs");
    fs::write(
        &out,
        format!(
            "pub const EMBEDDED_MANIFESTS: &[(&str, &str, &str, Option<&str>)] = &[\n{manifests}];\n\
             pub const EMBEDDED_MANAGER_RULES: &str = r####\"{managers}\"####;\n\
             pub const EMBEDDED_LINUX_MANAGER_RULES: Option<&str> = {linux_managers};\n\
             pub const EMBEDDED_WINDOWS_MANAGER_RULES: Option<&str> = {windows_managers};\n\
             pub const EMBEDDED_STACKS: &str = r####\"{stacks}\"####;\n\
             pub const EMBEDDED_DEPENDENCIES: &str = r####\"{dependencies}\"####;\n\
             pub const EMBEDDED_AI_TOOLS: &str = r####\"{ai_tools}\"####;\n"
        ),
    )
    .expect("写 embedded.rs");
}

fn entry(stem: &str, content: &str, platform: &str, manager: Option<&str>) -> String {
    let manager = match manager {
        Some(name) => format!("Some({name:?})"),
        None => "None".to_string(),
    };
    format!("    ({stem:?}, r####\"{content}\"####, {platform:?}, {manager}),\n")
}

/// 平台自己的包管理器规则是可选文件：没有就写 `None`，回退到根目录那份。
fn optional_const(text: Option<String>) -> String {
    match text {
        Some(text) => format!("Some(r####\"{text}\"####)"),
        None => "None".to_string(),
    }
}

fn stem_of(path: &std::path::Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .expect("manifest 文件名必须是 UTF-8")
        .to_string()
}

/// 目录下一层的 `.toml` 文件，按名字排序；`recursive` 预留给后续平台子目录。
fn toml_files(dir: &std::path::Path, _recursive: bool) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("读不到 manifests 目录 {}：{err}", dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    paths
}
