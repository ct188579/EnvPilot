#![cfg(unix)]
//! 扫描逻辑在假 OS 适配器上的回放：PATH 顺序、阴影、不在 PATH、探测失败。
//!
//! 这些用例装的是 unix 形状的机器（`/usr/bin`、`/opt/homebrew`）：假适配器按宿主
//! 的分隔符拼路径，Windows 上会把 `/usr/bin/git` 拼成 `/usr/bin\git`，与注册的命令
//! 对不上。Windows 的扫描逻辑由 Windows 专属用例覆盖，这里整体只在 unix 上跑。

use std::path::Path;

use envpilot_knowledge::{Platform, Registry};
use envpilot_os::{fake::FakeOs, Command, CommandOutput};
use envpilot_snapshot::{scan, Health, Snapshot, ToolSnapshot};

const FRAMEWORK_PYTHON: &str = "/Library/Frameworks/Python.framework/Versions/3.14/bin/python3";

fn output(stdout: &str) -> CommandOutput {
    CommandOutput {
        exit_code: Some(0),
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

/// 一台和开发机同形的机器：python.org 的 python3 排在 Homebrew 前面。
fn machine() -> FakeOs {
    let os = FakeOs::new();
    os.with_path_dirs([
        "/Library/Frameworks/Python.framework/Versions/3.14/bin",
        "/opt/homebrew/bin",
        "/usr/bin",
    ])
    .with_executable(FRAMEWORK_PYTHON)
    .with_executable("/opt/homebrew/bin/python3")
    .with_executable("/opt/homebrew/bin/brew")
    .with_executable("/usr/bin/git")
    .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
    .on(
        Command::new(FRAMEWORK_PYTHON, ["--version"]),
        output("Python 3.14.8\n"),
    )
    .on(
        Command::new("/opt/homebrew/bin/python3", ["--version"]),
        output("Python 3.15.2\n"),
    )
    .on(
        Command::new("/usr/bin/git", ["--version"]),
        output("git version 2.39.5 (Apple Git-154)\n"),
    );
    os
}

/// 这台机器是 macOS 形状的（Homebrew 前缀、/Library/Frameworks）：
/// 清单也固定用 macOS 的，不然在 Linux CI 上会加载 apt 清单而全线失败。
fn registry() -> Registry {
    Registry::embedded_for(Platform::Macos, None).expect("内嵌 manifest 必须能加载")
}

fn tool<'a>(snapshot: &'a Snapshot, id: &str) -> &'a ToolSnapshot {
    snapshot
        .tools
        .iter()
        .find(|tool| tool.id == id)
        .unwrap_or_else(|| panic!("快照里没有 {id}"))
}

#[test]
fn system_info_reports_homebrew_prefix_and_os_version() {
    // 系统信息本身按平台分支：这里明确按 macOS 回放，不看 CI 跑在哪个系统上。
    let system = envpilot_snapshot::platform::system_info_for(&machine(), Platform::Macos);

    assert_eq!(
        system.homebrew_prefix.as_deref(),
        Some(Path::new("/opt/homebrew"))
    );
    assert_eq!(system.os_version.as_deref(), Some("15.3"));
    assert_eq!(system.os, "macos");
}

#[test]
fn shadowed_homebrew_binary_is_reported_with_both_sides() {
    let snapshot = scan(&machine(), &registry());
    let python = tool(&snapshot, "python");

    assert_eq!(
        python.resolved_path.as_deref(),
        Some(Path::new(FRAMEWORK_PYTHON))
    );
    assert_eq!(python.version.as_deref(), Some("3.14.8"));
    assert_eq!(python.manager.as_deref(), Some("官方安装包"));
    assert_eq!(python.health, Health::Warning);

    let shadow = python.shadowed_by.as_deref().expect("应该报告阴影");
    assert!(shadow.contains("Homebrew 的 3.15.2"), "{shadow}");

    assert_eq!(python.candidates.len(), 2);
    assert_eq!(python.candidates[1].manager, "Homebrew");
    assert_eq!(python.candidates[1].version.as_deref(), Some("3.15.2"));
}

#[test]
fn healthy_tool_has_no_shadow_and_no_note() {
    let snapshot = scan(&machine(), &registry());
    let git = tool(&snapshot, "git");

    assert_eq!(git.health, Health::Ok);
    assert_eq!(git.manager.as_deref(), Some("系统自带"));
    assert_eq!(git.version.as_deref(), Some("2.39.5"));
    assert!(git.shadowed_by.is_none());
    assert!(git.note.is_none());
    assert!(git.on_path);
}

#[test]
fn different_binary_names_are_not_shadows() {
    // psql 与 postgres 都来自 Homebrew：它们名字不同，不能算互相遮挡。
    let os = FakeOs::new();
    os.with_path_dirs(["/opt/homebrew/bin"])
        .with_executable("/opt/homebrew/bin/brew")
        .with_executable("/opt/homebrew/bin/psql")
        .with_executable("/opt/homebrew/bin/postgres")
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/opt/homebrew/bin/psql", ["--version"]),
            output("psql (PostgreSQL) 18.6 (Homebrew)\n"),
        )
        .on(
            Command::new("/opt/homebrew/bin/postgres", ["--version"]),
            output("postgres (PostgreSQL) 18.6\n"),
        );

    let snapshot = scan(&os, &registry());
    let postgresql = tool(&snapshot, "postgresql");

    assert_eq!(postgresql.version.as_deref(), Some("18.6"));
    assert!(
        postgresql.shadowed_by.is_none(),
        "{:?}",
        postgresql.shadowed_by
    );
    assert_eq!(postgresql.health, Health::Ok);
}

#[test]
fn linux_shadowing_uses_the_system_package_manager_label() {
    // /usr/local/bin 里的 git 遮住了 /usr/bin 里由系统包管理器装的那份。
    let os = FakeOs::new();
    os.with_path_dirs(["/usr/local/bin", "/usr/bin"])
        .with_executable("/usr/local/bin/git")
        .with_executable("/usr/bin/git")
        .on(
            Command::new("/usr/local/bin/git", ["--version"]),
            output("git version 2.43.0\n"),
        )
        .on(
            Command::new("/usr/bin/git", ["--version"]),
            output("git version 2.39.0\n"),
        );

    let registry = Registry::load_for_manager(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests"),
        envpilot_knowledge::Platform::Linux,
        Some(envpilot_knowledge::Manager::Apt),
    )
    .expect("Linux manifest 必须能加载");

    let snapshot = scan(&os, &registry);
    let git = tool(&snapshot, "git");

    assert_eq!(
        git.resolved_path.as_deref(),
        Some(Path::new("/usr/local/bin/git"))
    );
    let shadow = git.shadowed_by.as_deref().expect("Linux 也要报阴影");
    assert!(shadow.contains("系统包管理器"), "{shadow}");
}

#[test]
fn tools_that_are_not_installed_are_absent() {
    let snapshot = scan(&machine(), &registry());

    for id in ["node", "java", "uv"] {
        let missing = tool(&snapshot, id);
        assert_eq!(missing.health, Health::Absent, "{id}");
        assert!(missing.resolved_path.is_none(), "{id}");
        assert!(missing.version.is_none(), "{id}");
        assert!(missing.candidates.is_empty(), "{id}");
    }
}

#[test]
fn installed_but_off_path_is_a_warning() {
    let os = machine();
    os.with_home("/Users/demo")
        .with_executable("/Users/demo/.local/bin/uv")
        .on(
            Command::new("/Users/demo/.local/bin/uv", ["--version"]),
            output("uv 0.13.1 (Homebrew 2026-10-14 aarch64-apple-darwin)\n"),
        );

    let snapshot = scan(&os, &registry());
    let uv = tool(&snapshot, "uv");

    assert!(!uv.on_path);
    assert_eq!(uv.health, Health::Warning);
    assert_eq!(uv.manager.as_deref(), Some("官方安装脚本"));
    assert_eq!(uv.version.as_deref(), Some("0.13.1"));
    assert_eq!(uv.note.as_deref(), Some("已安装但不在 PATH"));
}

#[test]
fn probe_failure_is_an_error_with_the_first_line_as_note() {
    let os = FakeOs::new();
    os.with_path_dirs(["/usr/bin"])
        .with_executable("/usr/bin/java")
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/usr/bin/java", ["-version"]),
            CommandOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: "The operation couldn't be completed. Unable to locate a Java Runtime.\n"
                    .to_string(),
            },
        );

    let snapshot = scan(&os, &registry());
    let java = tool(&snapshot, "java");

    assert_eq!(java.health, Health::Error);
    assert!(java.version.is_none());
    assert_eq!(
        java.note.as_deref(),
        Some("The operation couldn't be completed. Unable to locate a Java Runtime.")
    );
}

#[test]
fn unparsable_version_is_a_warning() {
    let os = FakeOs::new();
    os.with_path_dirs(["/usr/bin"])
        .with_executable("/usr/bin/git")
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/usr/bin/git", ["--version"]),
            output("git version unknown\n"),
        );

    let snapshot = scan(&os, &registry());
    let git = tool(&snapshot, "git");

    assert_eq!(git.health, Health::Warning);
    assert!(git.version.is_none());
    assert_eq!(git.note.as_deref(), Some("无法从探测输出里解析版本"));
}

#[test]
fn official_installer_off_path_is_found_and_labelled() {
    let os = FakeOs::new();
    os.with_path_dirs(["/opt/homebrew/bin", "/usr/bin"])
        .with_executable("/opt/homebrew/bin/brew")
        .with_executable("/usr/local/mysql/bin/mysql")
        .with_executable("/usr/local/mysql/bin/mysqld")
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/usr/local/mysql/bin/mysql", ["--version"]),
            output(
                "/usr/local/mysql/bin/mysql  Ver 9.7.4 for macos15 on arm64 (MySQL Community Server - GPL)\n",
            ),
        )
        .on(
            Command::new("/usr/local/mysql/bin/mysqld", ["--version"]),
            output(
                "/usr/local/mysql/bin/mysqld  Ver 9.7.4 for macos15 on arm64 (MySQL Community Server - GPL)\n",
            ),
        );

    let snapshot = scan(&os, &registry());
    let mysql = tool(&snapshot, "mysql");

    assert_eq!(mysql.health, Health::Warning);
    assert!(!mysql.on_path);
    assert_eq!(mysql.manager.as_deref(), Some("官方安装包"));
    assert_eq!(mysql.version.as_deref(), Some("9.7.4"));
    assert_eq!(mysql.note.as_deref(), Some("已安装但不在 PATH"));
    assert_eq!(mysql.candidates.len(), 2);
}

#[test]
fn a_symlink_is_attributed_to_the_manager_of_its_real_file() {
    let os = FakeOs::new();
    os.with_path_dirs(["/opt/homebrew/bin", "/usr/bin"])
        .with_executable("/opt/homebrew/bin/brew")
        .with_executable("/opt/homebrew/bin/mvn")
        .with_link(
            "/opt/homebrew/bin/mvn",
            "/Applications/IntelliJ IDEA.app/Contents/plugins/maven-plugin/lib/maven3/bin/mvn",
        )
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/opt/homebrew/bin/mvn", ["-version"]),
            output("Apache Maven 3.9.16 (2bdd9fddda4b155ebf8000e807eb73fd829a51d5)\n"),
        );

    let snapshot = scan(&os, &registry());
    let maven = tool(&snapshot, "maven");

    // 解析路径还是 PATH 里那条；归属跟着真实文件走：IntelliJ 自带的 Maven 不是 Homebrew 装的。
    assert_eq!(
        maven.resolved_path.as_deref(),
        Some(Path::new("/opt/homebrew/bin/mvn"))
    );
    assert_eq!(
        maven.real_path.as_deref(),
        Some(Path::new(
            "/Applications/IntelliJ IDEA.app/Contents/plugins/maven-plugin/lib/maven3/bin/mvn"
        ))
    );
    assert_eq!(maven.version.as_deref(), Some("3.9.16"));
    assert_eq!(maven.manager.as_deref(), Some("手动安装"));
    assert_eq!(maven.health, Health::Ok);
    assert!(maven.shadowed_by.is_none());
}

#[test]
fn a_symlink_and_its_target_are_one_binary_not_a_shadow() {
    let os = FakeOs::new();
    os.with_path_dirs(["/usr/local/bin", "/opt/homebrew/bin"])
        .with_executable("/opt/homebrew/bin/brew")
        .with_executable("/usr/local/bin/node")
        .with_executable("/opt/homebrew/bin/node")
        .with_link("/usr/local/bin/node", "/opt/homebrew/bin/node")
        .with_link(
            "/opt/homebrew/bin/node",
            "/opt/homebrew/Cellar/node/22.11.0/bin/node",
        )
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/usr/local/bin/node", ["--version"]),
            output("v22.11.0\n"),
        );

    let snapshot = scan(&os, &registry());
    let node = tool(&snapshot, "node");

    assert_eq!(node.candidates.len(), 1, "同一个文件不该算两条");
    assert_eq!(
        node.resolved_path.as_deref(),
        Some(Path::new("/usr/local/bin/node"))
    );
    assert_eq!(
        node.real_path.as_deref(),
        Some(Path::new("/opt/homebrew/Cellar/node/22.11.0/bin/node"))
    );
    assert_eq!(node.manager.as_deref(), Some("Homebrew"));
    assert_eq!(node.health, Health::Ok);
    assert!(node.shadowed_by.is_none());
    // 只探更靠前的那条，不去跑同一个文件的第二条 PATH 命中。
    assert!(
        !os.calls()
            .contains(&Command::new("/opt/homebrew/bin/node", ["--version"]))
    );
}
