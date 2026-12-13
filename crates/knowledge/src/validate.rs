use regex::Regex;

use crate::{
    catalog::{AiTools, Dependencies, Ecosystem, Stacks},
    managers::ManagerRules,
    manifest::{Detect, Install, Manifest, Service, Verify},
    placeholder,
};

/// 只输出版本号的参数。verify 里出现它们就算假验证，直接拒绝。
const VERSION_FLAGS: &[&str] = &["--version", "-version", "-V", "--v"];

/// 校验一份 manifest。任何一条不满足都让 `cargo test` 失败，而不是等到执行时才炸。
pub fn validate_manifest(manifest: &Manifest) -> Result<(), String> {
    if !is_kebab(&manifest.id) {
        return Err(format!(
            "id `{}` 只能由小写字母、数字和连字符组成",
            manifest.id
        ));
    }
    for (label, value) in [
        ("name", &manifest.name),
        ("name_en", &manifest.name_en),
        ("summary", &manifest.summary),
        ("summary_en", &manifest.summary_en),
    ] {
        if value.trim().is_empty() {
            return Err(format!("{label} 不能为空"));
        }
    }
    validate_detect(&manifest.detect)?;
    validate_install(&manifest.install)?;
    validate_verify(&manifest.verify)?;
    let names = validate_command(&manifest.uninstall, "uninstall")?;
    require_placeholder(&names, "formula", "uninstall")?;
    Ok(())
}

pub fn validate_manager_rules(rules: &ManagerRules) -> Result<(), String> {
    for (index, rule) in rules.rules.iter().enumerate() {
        let what = format!("rule[{index}]");
        match (&rule.prefix, &rule.contains) {
            (Some(_), None) | (None, Some(_)) => {}
            _ => return Err(format!("{what} 必须且只能写 prefix 或 contains 其中之一")),
        }
        if rule.manager.trim().is_empty() {
            return Err(format!("{what}.manager 不能为空"));
        }
        for template in [rule.prefix.as_ref(), rule.contains.as_ref()]
            .into_iter()
            .flatten()
        {
            for name in check_template(template, &what)? {
                if name != "brew_prefix" && name != "home" {
                    return Err(format!(
                        "{what} 只能引用 {{brew_prefix}} 或 {{home}}，不能引用 {{{name}}}"
                    ));
                }
            }
        }
    }
    Ok(())
}

pub fn validate_stacks(stacks: &Stacks) -> Result<(), String> {
    let mut ids: Vec<&str> = Vec::new();
    for stack in &stacks.stacks {
        let what = format!("stack `{}`", stack.id);
        if !is_kebab(&stack.id) {
            return Err(format!("{what} 的 id 只能由小写字母、数字和连字符组成"));
        }
        if ids.contains(&stack.id.as_str()) {
            return Err(format!("{what} 重复"));
        }
        ids.push(&stack.id);

        for (label, value) in [
            ("name", &stack.name),
            ("name_en", &stack.name_en),
            ("description", &stack.description),
            ("description_en", &stack.description_en),
        ] {
            if value.trim().is_empty() {
                return Err(format!("{what} 的 {label} 不能为空"));
            }
        }
        if stack.tools.is_empty() {
            return Err(format!("{what} 至少要有一个软件"));
        }
        for tool in &stack.tools {
            if !is_kebab(tool) {
                return Err(format!("{what} 里的软件 id `{tool}` 不合法"));
            }
            if stack.tools.iter().filter(|seen| *seen == tool).count() > 1 {
                return Err(format!("{what} 里的软件 `{tool}` 重复"));
            }
        }
        for dependency in &stack.dependencies {
            if !is_kebab(dependency) {
                return Err(format!("{what} 里的依赖 id `{dependency}` 不合法"));
            }
            if stack.dependencies.iter().filter(|seen| *seen == dependency).count() > 1 {
                return Err(format!("{what} 里的依赖 `{dependency}` 重复"));
            }
        }
    }
    Ok(())
}

pub fn validate_dependencies(dependencies: &Dependencies) -> Result<(), String> {
    let mut ids: Vec<&str> = Vec::new();
    for dependency in &dependencies.dependencies {
        let what = format!("项目依赖 `{}`", dependency.id);
        if !is_kebab(&dependency.id) {
            return Err(format!("{what} 的 id 只能由小写字母、数字和连字符组成"));
        }
        if ids.contains(&dependency.id.as_str()) {
            return Err(format!("{what} 重复"));
        }
        ids.push(&dependency.id);

        for (label, value) in [
            ("name", &dependency.name),
            ("name_en", &dependency.name_en),
        ] {
            if value.trim().is_empty() {
                return Err(format!("{what} 的 {label} 不能为空"));
            }
        }

        let Some(host) = dependency.url.strip_prefix("https://") else {
            return Err(format!("{what} 的 url 必须以 https:// 开头"));
        };
        if host.is_empty()
            || host.starts_with('/')
            || dependency.url.chars().any(char::is_whitespace)
        {
            return Err(format!("{what} 的 url 不是合法的官网地址"));
        }

        if dependency.snippet.trim().is_empty() {
            return Err(format!("{what} 的 snippet 不能为空：要能直接复制进项目"));
        }
        if dependency.ecosystem == Ecosystem::Maven && !dependency.snippet.contains("<dependency>")
        {
            return Err(format!("{what} 是 Maven 依赖，snippet 必须是 <dependency> 声明"));
        }

        for (label, note) in [
            ("note", dependency.note.as_deref()),
            ("note_en", dependency.note_en.as_deref()),
        ] {
            if note.is_some_and(|text| text.trim().is_empty()) {
                return Err(format!("{what} 的 {label} 不能是空字符串"));
            }
        }
    }
    Ok(())
}

pub fn validate_ai_tools(tools: &AiTools) -> Result<(), String> {
    let mut ids: Vec<&str> = Vec::new();
    for tool in &tools.tools {
        let what = format!("AI 工具 `{}`", tool.id);
        if !is_kebab(&tool.id) {
            return Err(format!("{what} 的 id 只能由小写字母、数字和连字符组成"));
        }
        if ids.contains(&tool.id.as_str()) {
            return Err(format!("{what} 重复"));
        }
        ids.push(&tool.id);

        for (label, value) in [
            ("name", &tool.name),
            ("vendor", &tool.vendor),
            ("vendor_en", &tool.vendor_en),
            ("kind", &tool.kind),
            ("kind_en", &tool.kind_en),
            ("description", &tool.description),
            ("description_en", &tool.description_en),
        ] {
            if value.trim().is_empty() {
                return Err(format!("{what} 的 {label} 不能为空"));
            }
        }

        let Some(host) = tool.url.strip_prefix("https://") else {
            return Err(format!("{what} 的 url 必须以 https:// 开头"));
        };
        if host.is_empty() || host.starts_with('/') || tool.url.chars().any(char::is_whitespace) {
            return Err(format!("{what} 的 url 不是合法的官网地址"));
        }
    }
    Ok(())
}

fn validate_detect(detect: &Detect) -> Result<(), String> {
    if detect.binaries.is_empty() {
        return Err("detect.binaries 不能为空".into());
    }
    for name in &detect.binaries {
        if !is_bare_name(name) {
            return Err(format!(
                "detect.binaries 里的 `{name}` 只能是可执行文件名，不能带路径或空格"
            ));
        }
    }
    for dir in &detect.search_dirs {
        check_template(dir, "detect.search_dirs")?;
    }
    if detect.probe.program != "{binary}" {
        return Err(
            "detect.probe.program 必须是 `{binary}`：版本探测只跑解析出来的那条二进制".into(),
        );
    }
    validate_command(&detect.probe, "detect.probe")?;
    if detect.parse.pattern.is_empty() {
        return Err("detect.parse.pattern 不能为空".into());
    }
    if detect.parse.group.is_empty() {
        return Err("detect.parse.group 不能为空".into());
    }
    let regex = Regex::new(&detect.parse.pattern)
        .map_err(|err| format!("detect.parse.pattern 不是合法正则：{err}"))?;
    if !regex
        .capture_names()
        .flatten()
        .any(|name| name == detect.parse.group)
    {
        return Err(format!(
            "detect.parse.pattern 里没有命名分组 `{}`",
            detect.parse.group
        ));
    }
    Ok(())
}

fn validate_install(install: &Install) -> Result<(), String> {
    let names = validate_command(&install.argv, "install.argv")?;
    require_placeholder(&names, "formula", "install.argv")?;
    if install.versions.is_empty() {
        return Err("install.versions 不能为空".into());
    }
    if let Some(service) = &install.service {
        validate_service(service)?;
    }

    let mut seen_versions: Vec<&str> = Vec::new();
    let mut seen_formulas: Vec<&str> = Vec::new();
    for entry in &install.versions {
        if entry.version.trim().is_empty() {
            return Err("install.versions[].version 不能为空".into());
        }
        if !is_formula(&entry.formula) {
            return Err(format!(
                "formula `{}` 只能是 Homebrew formula 名",
                entry.formula
            ));
        }
        if seen_versions.contains(&entry.version.as_str()) {
            return Err(format!("版本 {} 重复", entry.version));
        }
        if seen_formulas.contains(&entry.formula.as_str()) {
            return Err(format!("formula {} 重复", entry.formula));
        }
        seen_versions.push(&entry.version);
        seen_formulas.push(&entry.formula);

        if entry.service.as_deref().is_some_and(|name| name.trim().is_empty()) {
            return Err(format!("{} 的服务名不能是空字符串", entry.formula));
        }

        match &entry.bin_dir {
            Some(dir) => {
                check_template(dir, "install.versions[].bin_dir")?;
            }
            None if entry.keg_only => {
                return Err(format!("{} 是 keg-only，必须写 bin_dir", entry.formula));
            }
            None => {}
        }
        for name in &entry.binaries {
            if !is_bare_name(name) {
                return Err(format!("install.versions[].binaries 里的 `{name}` 不合法"));
            }
        }
        for var in &entry.env {
            if !is_env_name(&var.name) {
                return Err(format!("环境变量名 `{}` 不合法", var.name));
            }
            check_template(&var.value, "install.versions[].env")?;
        }
    }
    Ok(())
}

fn validate_service(service: &Service) -> Result<(), String> {
    for (what, command) in [
        ("install.service.start", &service.start),
        ("install.service.stop", &service.stop),
    ] {
        let names = validate_command(command, what)?;
        // Homebrew 按 formula 启停；系统包管理器按服务名启停（包名与服务名常常不同）。
        if !names.iter().any(|name| name == "formula" || name == "service") {
            return Err(format!("{what} 必须引用 {{formula}} 或 {{service}}"));
        }
    }
    Ok(())
}

fn validate_verify(verify: &Verify) -> Result<(), String> {
    if verify.checks.is_empty() {
        return Err("verify.checks 不能为空：装完必须真验证".into());
    }
    let mut ids: Vec<&str> = Vec::new();
    for check in &verify.checks {
        if !is_kebab(&check.id) {
            return Err(format!("verify check id `{}` 不合法", check.id));
        }
        if ids.contains(&check.id.as_str()) {
            return Err(format!("verify check id `{}` 重复", check.id));
        }
        ids.push(&check.id);

        validate_command(&check.argv, "verify.checks[].argv")?;
        for arg in &check.argv.args {
            if VERSION_FLAGS.contains(&arg.as_str()) {
                return Err(format!(
                    "verify check `{}` 不允许只跑版本参数 `{arg}`：必须真跑功能",
                    check.id
                ));
            }
        }
        for file in &check.files {
            if !is_bare_name(&file.name) || file.name.contains("..") {
                return Err(format!(
                    "verify check `{}` 的文件名 `{}` 只能是临时目录里的裸文件名",
                    check.id, file.name
                ));
            }
        }
        let expect = &check.expect;
        if expect.exit_code.is_none()
            && expect.stdout_contains.is_none()
            && expect.stdout_regex.is_none()
        {
            return Err(format!("verify check `{}` 的 expect 不能为空", check.id));
        }
        if let Some(pattern) = &expect.stdout_regex {
            Regex::new(pattern).map_err(|err| {
                format!(
                    "verify check `{}` 的 stdout_regex 不是合法正则：{err}",
                    check.id
                )
            })?;
        }
    }
    Ok(())
}

fn validate_command(command: &envpilot_os::Command, what: &str) -> Result<Vec<String>, String> {
    command
        .validate()
        .map_err(|err| format!("{what}：{err}"))?;
    let mut names: Vec<String> = Vec::new();
    for part in std::iter::once(&command.program).chain(command.args.iter()) {
        for name in check_template(part, what)? {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Ok(names)
}

fn check_template(template: &str, what: &str) -> Result<Vec<String>, String> {
    placeholder::scan(template).map_err(|err| format!("{what}：{err}"))
}

fn require_placeholder(names: &[String], wanted: &str, what: &str) -> Result<(), String> {
    if names.iter().any(|name| name == wanted) {
        Ok(())
    } else {
        Err(format!("{what} 必须引用 {{{wanted}}}"))
    }
}

fn is_kebab(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_bare_name(value: &str) -> bool {
    !value.is_empty() && !value.contains('/') && !value.chars().any(char::is_whitespace)
}

fn is_formula(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
}

fn is_env_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_uppercase() || first == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{AiTool, Dependency, Ecosystem, Stack},
        manifest::{Manifest, Service},
        managers::ManagerRule,
    };

    fn baseline() -> Manifest {
        toml::from_str(include_str!("../tests/data/demo.toml")).expect("基线 manifest 必须能解析")
    }

    #[test]
    fn baseline_is_valid() {
        validate_manifest(&baseline()).expect("基线 manifest 必须通过校验");
    }

    #[test]
    fn id_must_be_kebab_case() {
        let mut manifest = baseline();
        manifest.id = "Demo".into();
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn detect_binaries_must_be_bare_names() {
        let mut manifest = baseline();
        manifest.detect.binaries = vec!["/usr/bin/demo".into()];
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn probe_must_run_the_resolved_binary() {
        let mut manifest = baseline();
        manifest.detect.probe.program = "demo".into();
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn parse_pattern_must_compile_and_expose_the_group() {
        let mut manifest = baseline();
        manifest.detect.parse.pattern = "demo (".into();
        assert!(validate_manifest(&manifest).is_err());

        let mut manifest = baseline();
        manifest.detect.parse.pattern = "demo ([0-9.]+)".into();
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn search_dirs_reject_unknown_placeholders() {
        let mut manifest = baseline();
        manifest.detect.search_dirs = vec!["{cwd}/bin".into()];
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn install_argv_must_reference_the_formula() {
        let mut manifest = baseline();
        manifest.install.argv = envpilot_os::Command::new("brew", ["install", "demo"]);
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn formula_must_not_look_like_a_flag() {
        let mut manifest = baseline();
        manifest.install.versions[0].formula = "--force".into();
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn keg_only_versions_need_a_bin_dir() {
        let mut manifest = baseline();
        manifest.install.versions[0].keg_only = true;
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn service_commands_must_reference_the_formula_and_stay_argv() {
        let mut manifest = baseline();
        manifest.install.service = Some(Service {
            start: envpilot_os::Command::new("brew", ["services", "start", "{formula}"]),
            stop: envpilot_os::Command::new("brew", ["services", "stop", "{formula}"]),
        });
        assert!(validate_manifest(&manifest).is_ok());

        let mut missing_formula = manifest.clone();
        missing_formula.install.service = Some(Service {
            start: envpilot_os::Command::new("brew", ["services", "start", "demo"]),
            stop: envpilot_os::Command::new("brew", ["services", "stop", "{formula}"]),
        });
        assert!(validate_manifest(&missing_formula).is_err());

        let mut shell = manifest.clone();
        shell.install.service = Some(Service {
            start: envpilot_os::Command::new("bash", ["-c", "brew services start {formula}"]),
            stop: envpilot_os::Command::new("brew", ["services", "stop", "{formula}"]),
        });
        assert!(validate_manifest(&shell).is_err());
    }

    #[test]
    fn duplicate_versions_and_formulas_are_rejected() {
        let mut manifest = baseline();
        let mut clone = manifest.install.versions[0].clone();
        clone.version = "2.0.0".into();
        manifest.install.versions.push(clone);
        assert!(validate_manifest(&manifest).is_err(), "formula 重复");

        let mut manifest = baseline();
        let mut clone = manifest.install.versions[0].clone();
        clone.formula = "demo@2".into();
        manifest.install.versions.push(clone);
        assert!(validate_manifest(&manifest).is_err(), "版本重复");
    }

    #[test]
    fn verify_must_not_just_print_a_version() {
        let mut manifest = baseline();
        manifest.verify.checks[0].argv = envpilot_os::Command::new("{binary}", ["--version"]);
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn verify_needs_checks_and_expectations() {
        let mut manifest = baseline();
        manifest.verify.checks.clear();
        assert!(validate_manifest(&manifest).is_err());

        let mut manifest = baseline();
        manifest.verify.checks[0].expect = crate::manifest::Expect {
            exit_code: None,
            stdout_contains: None,
            stdout_regex: None,
        };
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn verify_files_stay_inside_the_temp_dir() {
        let mut manifest = baseline();
        manifest.verify.checks[0].files = vec![crate::manifest::CheckFile {
            name: "../escape".into(),
            contents: String::new(),
        }];
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn commands_may_not_be_shells() {
        let mut manifest = baseline();
        manifest.uninstall = envpilot_os::Command::new("bash", ["-c", "brew uninstall {formula}"]);
        assert!(validate_manifest(&manifest).is_err());
    }

    #[test]
    fn manager_rules_need_exactly_one_matcher() {
        let both = ManagerRules {
            rules: vec![ManagerRule {
                prefix: Some("/usr/bin/".into()),
                contains: Some("/bin/".into()),
                manager: "系统自带".into(),
            }],
        };
        assert!(validate_manager_rules(&both).is_err());

        let neither = ManagerRules {
            rules: vec![ManagerRule {
                prefix: None,
                contains: None,
                manager: "系统自带".into(),
            }],
        };
        assert!(validate_manager_rules(&neither).is_err());
    }

    #[test]
    fn manager_rules_only_reference_brew_prefix_and_home() {
        let rules = ManagerRules {
            rules: vec![ManagerRule {
                prefix: Some("{tmp}/".into()),
                contains: None,
                manager: "临时".into(),
            }],
        };
        assert!(validate_manager_rules(&rules).is_err());
    }

    fn stack(id: &str, tools: &[&str]) -> Stack {
        Stack {
            id: id.into(),
            name: "组合".into(),
            name_en: "Stack".into(),
            description: "说明".into(),
            description_en: "Description".into(),
            tools: tools.iter().map(|tool| (*tool).to_string()).collect(),
            dependencies: Vec::new(),
        }
    }

    fn ai_tool(id: &str, url: &str) -> AiTool {
        AiTool {
            id: id.into(),
            name: "工具".into(),
            vendor: "厂商".into(),
            vendor_en: "Vendor".into(),
            kind: "IDE".into(),
            kind_en: "IDE".into(),
            description: "说明".into(),
            description_en: "Description".into(),
            url: url.into(),
            note: None,
            note_en: None,
        }
    }

    #[test]
    fn stacks_need_tools_and_unique_ids() {
        let ok = Stacks {
            stacks: vec![stack("java-backend", &["java", "mysql"])],
        };
        assert!(validate_stacks(&ok).is_ok());

        let empty = Stacks {
            stacks: vec![stack("java-backend", &[])],
        };
        assert!(validate_stacks(&empty).is_err());

        let duplicated = Stacks {
            stacks: vec![stack("java-backend", &["java", "java"])],
        };
        assert!(validate_stacks(&duplicated).is_err());

        let same_id = Stacks {
            stacks: vec![stack("java-backend", &["java"]), stack("java-backend", &["java"])],
        };
        assert!(validate_stacks(&same_id).is_err());
    }

    #[test]
    fn ai_tool_urls_must_be_https() {
        let ok = AiTools {
            tools: vec![ai_tool("qoder", "https://qoder.cn")],
        };
        assert!(validate_ai_tools(&ok).is_ok());

        for url in ["http://qoder.cn", "https://", "https://qoder.cn/a b"] {
            let bad = AiTools {
                tools: vec![ai_tool("qoder", url)],
            };
            assert!(validate_ai_tools(&bad).is_err(), "{url} 应该被拒绝");
        }
    }

    #[test]
    fn ai_tool_ids_must_be_unique() {
        let duplicated = AiTools {
            tools: vec![
                ai_tool("qoder", "https://qoder.cn"),
                ai_tool("qoder", "https://qoder.cn"),
            ],
        };
        assert!(validate_ai_tools(&duplicated).is_err());
    }

    fn dependency(id: &str) -> Dependency {
        Dependency {
            id: id.into(),
            name: "依赖".into(),
            name_en: "Dependency".into(),
            ecosystem: Ecosystem::Maven,
            url: "https://example.com".into(),
            snippet: "<dependency></dependency>".into(),
            note: None,
            note_en: None,
        }
    }

    #[test]
    fn dependencies_need_a_https_url_and_a_snippet() {
        let ok = Dependencies {
            dependencies: vec![dependency("ok")],
        };
        assert!(validate_dependencies(&ok).is_ok());

        for url in ["http://example.com", "https://", "https://a b"] {
            let mut item = dependency("ok");
            item.url = url.into();
            let bad = Dependencies {
                dependencies: vec![item],
            };
            assert!(validate_dependencies(&bad).is_err(), "{url} 应该被拒绝");
        }

        let mut item = dependency("ok");
        item.snippet = "  ".into();
        let bad = Dependencies {
            dependencies: vec![item],
        };
        assert!(validate_dependencies(&bad).is_err());
    }

    #[test]
    fn maven_dependencies_need_a_dependency_block() {
        let mut item = dependency("ok");
        item.snippet = "implementation(\"g:a:1\")".into();
        let bad = Dependencies {
            dependencies: vec![item.clone()],
        };
        assert!(validate_dependencies(&bad).is_err());

        // 同样的片段换成 Gradle 生态就合法：只有 Maven 才要求 <dependency>。
        item.ecosystem = Ecosystem::Gradle;
        let ok = Dependencies {
            dependencies: vec![item],
        };
        assert!(validate_dependencies(&ok).is_ok());
    }

    #[test]
    fn dependency_ids_must_be_unique() {
        let duplicated = Dependencies {
            dependencies: vec![dependency("same"), dependency("same")],
        };
        assert!(validate_dependencies(&duplicated).is_err());

        let bad = Dependencies {
            dependencies: vec![dependency("Bad_Id")],
        };
        assert!(validate_dependencies(&bad).is_err());
    }
}
