//! 目录拼装：manifest 的静态信息 + 快照里的安装状态。

use envpilot_knowledge::{Platform, Registry};
use envpilot_os::{fake::FakeOs, Command, CommandOutput};
use envpilot_snapshot::{catalog, scan, Health};

fn output(stdout: &str) -> CommandOutput {
    CommandOutput {
        exit_code: Some(0),
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn machine() -> FakeOs {
    let os = FakeOs::new();
    os.with_path_dirs(["/usr/bin"])
        .with_executable("/usr/bin/git")
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/usr/bin/git", ["--version"]),
            output("git version 2.39.5 (Apple Git-154)\n"),
        );
    os
}

/// 目录测试用的是 macOS 形状的机器，清单也固定成 macOS 的，与 CI 跑在哪个系统无关。
fn registry() -> Registry {
    Registry::embedded_for(Platform::Macos, None).expect("内嵌 manifest 必须能加载")
}

#[test]
fn catalog_joins_manifest_versions_with_scanned_state() {
    let registry = registry();
    let snapshot = scan(&machine(), &registry);
    let catalog = catalog(&registry, &snapshot);

    let git = catalog
        .software
        .iter()
        .find(|item| item.id == "git")
        .expect("目录里应该有 git");
    assert_eq!(git.installed_version.as_deref(), Some("2.39.5"));
    assert_eq!(git.health, Health::Ok);
    assert_eq!(git.manager, "Homebrew");
    assert_eq!(git.installed_manager.as_deref(), Some("系统自带"));
    assert_eq!(git.versions, vec!["2.56.1".to_string()]);
    // 系统自带的 git 不来自任何 formula，manifest 里没有「现在生效的版本」，也不能卸载。
    assert_eq!(git.active_version, None);
    assert!(!git.removable);

    let mysql = catalog
        .software
        .iter()
        .find(|item| item.id == "mysql")
        .expect("目录里应该有 mysql");
    assert_eq!(mysql.installed_version, None);
    assert_eq!(mysql.health, Health::Absent);
    assert!(mysql.versions.contains(&"9.7.4.1".to_string()));
}

#[test]
fn the_version_in_effect_is_the_formula_behind_the_resolved_binary() {
    let os = FakeOs::new();
    os.with_path_dirs(["/opt/homebrew/bin", "/usr/bin"])
        .with_executable("/opt/homebrew/bin/brew")
        .with_executable("/opt/homebrew/bin/mysql")
        .with_executable("/opt/homebrew/bin/mysqld")
        .with_link(
            "/opt/homebrew/bin/mysql",
            "/opt/homebrew/Cellar/mysql@9.7/9.7.4.1/bin/mysql",
        )
        .with_link(
            "/opt/homebrew/bin/mysqld",
            "/opt/homebrew/Cellar/mysql@9.7/9.7.4.1/bin/mysqld",
        )
        .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
        .on(
            Command::new("/opt/homebrew/bin/mysql", ["--version"]),
            output("/opt/homebrew/bin/mysql  Ver 9.7.4.1 for macos15 on arm64\n"),
        )
        .on(
            Command::new("/opt/homebrew/bin/mysqld", ["--version"]),
            output("/opt/homebrew/bin/mysqld  Ver 9.7.4.1 for macos15 on arm64\n"),
        );
    let registry = registry();
    let catalog = catalog(&registry, &scan(&os, &registry));

    let mysql = catalog
        .software
        .iter()
        .find(|item| item.id == "mysql")
        .expect("目录里应该有 mysql");
    assert_eq!(mysql.active_version.as_deref(), Some("9.7.4.1"));
    assert!(mysql.removable);

    // 没装的软件没有生效版本，也没法卸载。
    let redis = catalog
        .software
        .iter()
        .find(|item| item.id == "redis")
        .expect("目录里应该有 redis");
    assert_eq!(redis.active_version, None);
    assert!(!redis.removable);
}

#[test]
fn catalog_carries_stacks_and_ai_tools_from_the_repo() {
    let registry = registry();
    let snapshot = scan(&machine(), &registry);
    let catalog = catalog(&registry, &snapshot);

    assert!(!catalog.stacks.is_empty());
    assert!(!catalog.dependencies.is_empty());
    assert!(!catalog.ai_tools.is_empty());
    for stack in &catalog.stacks {
        for tool in &stack.tools {
            assert!(
                catalog.software.iter().any(|item| &item.id == tool),
                "技术栈 {} 引用了目录里没有的软件 {tool}",
                stack.id
            );
        }
        for dependency in &stack.dependencies {
            assert!(
                catalog.dependencies.iter().any(|item| &item.id == dependency),
                "技术栈 {} 引用了目录里没有的依赖 {dependency}",
                stack.id
            );
        }
    }
}

#[test]
fn catalog_payload_uses_the_camel_case_contract_frontend_reads() {
    let registry = registry();
    let catalog = catalog(&registry, &scan(&machine(), &registry));
    let payload = serde_json::to_value(&catalog).expect("目录必须能序列化");

    let stack = payload["stacks"]
        .as_array()
        .and_then(|stacks| stacks.iter().find(|stack| stack["id"] == "java-backend"))
        .expect("目录里应该有 java-backend 技术栈");
    assert!(
        stack["dependencies"]
            .as_array()
            .is_some_and(|list| !list.is_empty()),
        "技术栈要带上项目依赖 id"
    );

    let dependency = payload["dependencies"]
        .as_array()
        .and_then(|list| list.iter().find(|item| item["id"] == "mybatis-plus"))
        .expect("Java 技术栈必须包含 MyBatis-Plus");
    assert_eq!(dependency["nameEn"], "MyBatis-Plus");
    assert_eq!(dependency["ecosystem"], "maven");
    assert!(
        dependency["snippet"]
            .as_str()
            .is_some_and(|snippet| snippet.contains("<artifactId>mybatis-plus-spring-boot3-starter</artifactId>")),
        "复制进项目的片段必须是完整的 <dependency> 声明"
    );
}
