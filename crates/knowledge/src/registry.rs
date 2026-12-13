use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use crate::{
    catalog::{AiTools, Dependencies, Stacks},
    error::KnowledgeError,
    managers::ManagerRules,
    manifest::{Manager, Manifest},
    platform::Platform,
    validate::{
        validate_ai_tools, validate_dependencies, validate_manager_rules, validate_manifest,
        validate_stacks,
    },
};

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

const MANAGERS_STEM: &str = "_managers";
const STACKS_STEM: &str = "_stacks";
const DEPENDENCIES_STEM: &str = "_dependencies";
const AI_TOOLS_STEM: &str = "_ai-tools";

/// 平台目录下按包管理器分软件：`linux/apt/`、`linux/dnf/`、`windows/winget/`。
const MANAGER_DIRS: &[(&str, Manager)] = &[
    ("apt", Manager::Apt),
    ("dnf", Manager::Dnf),
    ("winget", Manager::Winget),
];

/// 仓库里全部 manifest、包管理器规则，以及技术栈 / 项目依赖 / AI 工具目录。
///
/// `manifests` 只装当前平台的软件；`known` 记录所有平台出现过的 id，
/// 用来校验技术栈的引用——技术栈跨平台共享，不必每个平台都写全。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registry {
    manifests: BTreeMap<String, Manifest>,
    known: BTreeSet<String>,
    manager_rules: ManagerRules,
    stacks: Stacks,
    dependencies: Dependencies,
    ai_tools: AiTools,
}

/// `manifests/` 根目录里以 `_` 开头的预留配置文件。
#[derive(Default)]
struct Reserved {
    managers: Option<(String, String)>,
    stacks: Option<(String, String)>,
    dependencies: Option<(String, String)>,
    ai_tools: Option<(String, String)>,
}

impl Reserved {
    fn slot(&mut self, stem: &str) -> Option<&mut Option<(String, String)>> {
        match stem {
            MANAGERS_STEM => Some(&mut self.managers),
            STACKS_STEM => Some(&mut self.stacks),
            DEPENDENCIES_STEM => Some(&mut self.dependencies),
            AI_TOOLS_STEM => Some(&mut self.ai_tools),
            _ => None,
        }
    }

    fn require(self) -> Result<[(String, String); 4], KnowledgeError> {
        Ok([
            self.managers
                .ok_or(KnowledgeError::Missing("manifests/_managers.toml"))?,
            self.stacks
                .ok_or(KnowledgeError::Missing("manifests/_stacks.toml"))?,
            self.dependencies
                .ok_or(KnowledgeError::Missing("manifests/_dependencies.toml"))?,
            self.ai_tools
                .ok_or(KnowledgeError::Missing("manifests/_ai-tools.toml"))?,
        ])
    }
}

impl Registry {
    /// 从磁盘读 `manifests/`，只加载当前平台的软件。
    pub fn load_from_dir(dir: &Path) -> Result<Self, KnowledgeError> {
        let platform = Platform::current();
        Self::load_for_manager(dir, platform, default_manager(platform))
    }

    /// 指定平台加载：根目录是 macOS，`linux/`、`windows/` 是对应平台；
    /// 平台目录下再按包管理器分 `apt/`、`dnf/`、`winget/`。
    pub fn load_for(dir: &Path, platform: Platform) -> Result<Self, KnowledgeError> {
        Self::load_for_manager(dir, platform, default_manager(platform))
    }

    /// 同 [`Registry::load_for`]，但明确指定 Linux / Windows 用哪个包管理器的清单。
    pub fn load_for_manager(
        dir: &Path,
        platform: Platform,
        manager: Option<Manager>,
    ) -> Result<Self, KnowledgeError> {
        let mut sources = Vec::new();
        let mut reserved = Reserved::default();
        for (file, stem, text) in read_toml_files(dir)? {
            match reserved.slot(&stem) {
                Some(slot) => *slot = Some((file, text)),
                None if !stem.starts_with('_') => {
                    sources.push((file, stem, text, Platform::Macos, None));
                }
                None => {}
            }
        }

        let mut platform_managers = None;
        if let Some(name) = platform.dir_name() {
            let platform_dir = dir.join(name);
            if platform_dir.is_dir() {
                // 平台根只放共享的包管理器规则。
                for (file, stem, text) in read_toml_files(&platform_dir)? {
                    if stem == MANAGERS_STEM {
                        platform_managers = Some((file, text));
                    }
                }
                for (dir_name, source_manager) in MANAGER_DIRS {
                    let manager_dir = platform_dir.join(dir_name);
                    if !manager_dir.is_dir() {
                        continue;
                    }
                    for (file, stem, text) in read_toml_files(&manager_dir)? {
                        if stem.starts_with('_') {
                            continue;
                        }
                        sources.push((
                            file,
                            stem,
                            text,
                            platform,
                            Some(*source_manager),
                        ));
                    }
                }
            }
        }

        let [managers, stacks, dependencies, ai_tools] = reserved.require()?;
        Self::build(
            sources,
            platform_managers.unwrap_or(managers),
            stacks,
            dependencies,
            ai_tools,
            platform,
            manager,
        )
    }

    /// 编译期嵌进二进制的那份注册表（Linux 默认 apt，Windows 默认 winget）。
    pub fn embedded() -> Result<Self, KnowledgeError> {
        let platform = Platform::current();
        Self::embedded_for(platform, default_manager(platform))
    }

    /// 同 [`Registry::embedded`]，但明确指定平台的包管理器清单。
    pub fn embedded_for(
        platform: Platform,
        manager: Option<Manager>,
    ) -> Result<Self, KnowledgeError> {
        let sources = EMBEDDED_MANIFESTS
            .iter()
            .map(|(stem, text, source, source_manager)| {
                let source_platform =
                    Platform::from_dir_name(source).unwrap_or(Platform::Macos);
                let file = match (source_platform.dir_name(), source_manager) {
                    (Some(dir), Some(manager)) => {
                        format!("manifests/{dir}/{manager}/{stem}.toml")
                    }
                    (Some(dir), None) => format!("manifests/{dir}/{stem}.toml"),
                    (None, _) => format!("manifests/{stem}.toml"),
                };
                (
                    file,
                    (*stem).to_string(),
                    (*text).to_string(),
                    source_platform,
                    source_manager.and_then(manager_from_id),
                )
            })
            .collect();
        let managers = match platform {
            Platform::Linux => EMBEDDED_LINUX_MANAGER_RULES,
            Platform::Windows => EMBEDDED_WINDOWS_MANAGER_RULES,
            Platform::Macos => None,
        }
        .map(|text| {
            (
                format!("manifests/{}/_managers.toml", platform.id()),
                text.to_string(),
            )
        })
        .unwrap_or_else(|| {
            (
                "manifests/_managers.toml".to_string(),
                EMBEDDED_MANAGER_RULES.to_string(),
            )
        });
        Self::build(
            sources,
            managers,
            (
                "manifests/_stacks.toml".to_string(),
                EMBEDDED_STACKS.to_string(),
            ),
            (
                "manifests/_dependencies.toml".to_string(),
                EMBEDDED_DEPENDENCIES.to_string(),
            ),
            (
                "manifests/_ai-tools.toml".to_string(),
                EMBEDDED_AI_TOOLS.to_string(),
            ),
            platform,
            manager,
        )
    }

    fn build(
        sources: Vec<(String, String, String, Platform, Option<Manager>)>,
        managers: (String, String),
        stacks: (String, String),
        dependencies: (String, String),
        ai_tools: (String, String),
        platform: Platform,
        manager: Option<Manager>,
    ) -> Result<Self, KnowledgeError> {
        let (managers_file, managers_text) = managers;
        let manager_rules: ManagerRules =
            toml::from_str(&managers_text).map_err(|source| KnowledgeError::Parse {
                file: managers_file.clone(),
                source,
            })?;
        validate_manager_rules(&manager_rules).map_err(|message| KnowledgeError::Invalid {
            file: managers_file,
            message,
        })?;

        let (stacks_file, stacks_text) = stacks;
        let stacks: Stacks =
            toml::from_str(&stacks_text).map_err(|source| KnowledgeError::Parse {
                file: stacks_file.clone(),
                source,
            })?;
        validate_stacks(&stacks).map_err(|message| KnowledgeError::Invalid {
            file: stacks_file.clone(),
            message,
        })?;

        let (dependencies_file, dependencies_text) = dependencies;
        let dependencies: Dependencies = toml::from_str(&dependencies_text).map_err(|source| {
            KnowledgeError::Parse {
                file: dependencies_file.clone(),
                source,
            }
        })?;
        validate_dependencies(&dependencies).map_err(|message| KnowledgeError::Invalid {
            file: dependencies_file.clone(),
            message,
        })?;

        let (ai_tools_file, ai_tools_text) = ai_tools;
        let ai_tools: AiTools =
            toml::from_str(&ai_tools_text).map_err(|source| KnowledgeError::Parse {
                file: ai_tools_file.clone(),
                source,
            })?;
        validate_ai_tools(&ai_tools).map_err(|message| KnowledgeError::Invalid {
            file: ai_tools_file,
            message,
        })?;

        let mut manifests = BTreeMap::new();
        let mut known = BTreeSet::new();
        for (file, stem, text, source_platform, source_manager) in sources {
            let manifest: Manifest = toml::from_str(&text).map_err(|source| {
                KnowledgeError::Parse {
                    file: file.clone(),
                    source,
                }
            })?;
            if manifest.id != stem {
                return Err(KnowledgeError::Invalid {
                    file,
                    message: format!("id `{}` 与文件名 `{stem}` 不一致", manifest.id),
                });
            }
            validate_manifest(&manifest).map_err(|message| KnowledgeError::Invalid {
                file: file.clone(),
                message,
            })?;
            known.insert(manifest.id.clone());
            if source_platform != platform {
                continue;
            }
            // Linux / Windows 可能有多套包管理器清单，只收当前系统匹配的那套。
            if matches!(platform, Platform::Linux | Platform::Windows)
                && source_manager != manager
            {
                continue;
            }
            let id = manifest.id.clone();
            if manifests.insert(id.clone(), manifest).is_some() {
                return Err(KnowledgeError::Duplicate(id));
            }
        }

        for stack in &stacks.stacks {
            for tool in &stack.tools {
                if !known.contains(tool) {
                    return Err(KnowledgeError::Invalid {
                        file: stacks_file.clone(),
                        message: format!("stack `{}` 引用了不存在的软件 `{tool}`", stack.id),
                    });
                }
            }
            for dependency in &stack.dependencies {
                if !dependencies
                    .dependencies
                    .iter()
                    .any(|item| item.id == *dependency)
                {
                    return Err(KnowledgeError::Invalid {
                        file: stacks_file.clone(),
                        message: format!(
                            "stack `{}` 引用了不存在的项目依赖 `{dependency}`",
                            stack.id
                        ),
                    });
                }
            }
        }

        Ok(Self {
            manifests,
            known,
            manager_rules,
            stacks,
            dependencies,
            ai_tools,
        })
    }

    /// 当前平台按 id 排序的全部 manifest。
    pub fn manifests(&self) -> impl Iterator<Item = &Manifest> {
        self.manifests.values()
    }

    pub fn manifest(&self, id: &str) -> Option<&Manifest> {
        self.manifests.get(id)
    }

    /// 所有平台出现过的软件 id；技术栈引用校验用它。
    pub fn known_ids(&self) -> impl Iterator<Item = &str> {
        self.known.iter().map(String::as_str)
    }

    pub fn manager_rules(&self) -> &ManagerRules {
        &self.manager_rules
    }

    pub fn stacks(&self) -> &Stacks {
        &self.stacks
    }

    /// 技术栈引用的项目依赖定义；EnvPilot 不安装它们，只展示和复制声明。
    pub fn dependencies(&self) -> &Dependencies {
        &self.dependencies
    }

    pub fn ai_tools(&self) -> &AiTools {
        &self.ai_tools
    }
}

/// 没显式指定包管理器时的默认清单：Debian 系用 apt，Windows 用 winget。
fn default_manager(platform: Platform) -> Option<Manager> {
    match platform {
        Platform::Linux => Some(Manager::Apt),
        Platform::Windows => Some(Manager::Winget),
        Platform::Macos => None,
    }
}

fn manager_from_id(id: &str) -> Option<Manager> {
    match id {
        "apt" => Some(Manager::Apt),
        "dnf" => Some(Manager::Dnf),
        "winget" => Some(Manager::Winget),
        _ => None,
    }
}

/// 目录下一层的 `.toml` 文件，按路径排序，返回（文件路径、去扩展名的 stem、内容）。
fn read_toml_files(dir: &Path) -> Result<Vec<(String, String, String)>, KnowledgeError> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|source| KnowledgeError::Io {
            file: dir.display().to_string(),
            source,
        })?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();

    let mut files = Vec::new();
    for path in paths {
        let file = path.display().to_string();
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_string();
        let text = fs::read_to_string(&path).map_err(|source| KnowledgeError::Io {
            file: file.clone(),
            source,
        })?;
        // Windows 的 checkout（core.autocrlf）会把换行变成 CRLF，而编译期内嵌的文本
        // 已被 rustc 归一成 LF：两边比的是同一份 manifest，换行不该造成差异。
        let text = text.replace("\r\n", "\n");
        files.push((file, stem, text));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manager;

    fn repo_manifests() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../manifests")
    }

    fn empty(file: &str) -> (String, String) {
        (file.to_string(), String::new())
    }

    #[test]
    fn repo_manifests_load_and_validate() {
        let registry = Registry::load_from_dir(&repo_manifests()).expect("仓库 manifest 必须合法");
        assert!(registry.manifest("python").is_some());
        assert!(!registry.manager_rules().rules.is_empty());
        assert!(!registry.stacks().stacks.is_empty());
        assert!(!registry.dependencies().dependencies.is_empty());
        assert!(!registry.ai_tools().tools.is_empty());
    }

    #[test]
    fn embedded_registry_matches_the_repo() {
        let from_disk = Registry::load_from_dir(&repo_manifests()).unwrap();
        let embedded = Registry::embedded().unwrap();
        assert_eq!(from_disk, embedded, "内嵌的 manifest 与磁盘不一致，改了 manifests/ 记得重新编译");
    }

    #[test]
    fn a_crlf_checkout_reads_exactly_like_lf() {
        // Windows 的 checkout 可能是 CRLF：内嵌文本已被 rustc 归一成 LF，
        // 磁盘这边也必须归一，否则同一份 manifest 会被当成两份不同的数据。
        let dir = std::env::temp_dir().join(format!("envpilot-crlf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let lf = include_str!("../tests/data/demo.toml");
        fs::write(dir.join("demo.toml"), lf.replace('\n', "\r\n")).unwrap();

        let files = read_toml_files(&dir).unwrap();

        assert_eq!(files.len(), 1);
        assert!(!files[0].2.contains('\r'), "读进来的文本必须已经没有 CR");
        assert_eq!(files[0].2, lf);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn id_must_match_file_name() {
        let sources = vec![(
            "manifests/demo.toml".to_string(),
            "other".to_string(),
            include_str!("../tests/data/demo.toml").to_string(),
            Platform::Macos,
            None,
        )];
        let err = Registry::build(
            sources,
            empty("manifests/_managers.toml"),
            empty("manifests/_stacks.toml"),
            empty("manifests/_dependencies.toml"),
            empty("manifests/_ai-tools.toml"),
            Platform::Macos,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, KnowledgeError::Invalid { .. }), "{err}");
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let text = include_str!("../tests/data/demo.toml").to_string();
        let sources = vec![
            (
                "manifests/demo.toml".to_string(),
                "demo".to_string(),
                text.clone(),
                Platform::Macos,
                None,
            ),
            (
                "manifests/demo.toml".to_string(),
                "demo".to_string(),
                text,
                Platform::Macos,
                None,
            ),
        ];
        let err = Registry::build(
            sources,
            empty("manifests/_managers.toml"),
            empty("manifests/_stacks.toml"),
            empty("manifests/_dependencies.toml"),
            empty("manifests/_ai-tools.toml"),
            Platform::Macos,
            None,
        )
        .unwrap_err();
        assert!(
            matches!(&err, KnowledgeError::Duplicate(id) if id.as_str() == "demo"),
            "{err}"
        );
    }

    #[test]
    fn stacks_may_only_reference_known_software() {
        let sources = vec![(
            "manifests/demo.toml".to_string(),
            "demo".to_string(),
            include_str!("../tests/data/demo.toml").to_string(),
            Platform::Macos,
            None,
        )];
        let stacks = (
            "manifests/_stacks.toml".to_string(),
            "[[stack]]\nid = \"broken\"\nname = \"坏的\"\nname_en = \"Broken\"\ndescription = \"引用了不存在的软件\"\ndescription_en = \"References a missing tool\"\ntools = [\"nope\"]\n"
                .to_string(),
        );
        let err = Registry::build(
            sources,
            empty("manifests/_managers.toml"),
            stacks,
            empty("manifests/_dependencies.toml"),
            empty("manifests/_ai-tools.toml"),
            Platform::Macos,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, KnowledgeError::Invalid { .. }), "{err}");
    }

    #[test]
    fn stacks_may_only_reference_known_dependencies() {
        let sources = vec![(
            "manifests/demo.toml".to_string(),
            "demo".to_string(),
            include_str!("../tests/data/demo.toml").to_string(),
            Platform::Macos,
            None,
        )];
        let stacks = (
            "manifests/_stacks.toml".to_string(),
            "[[stack]]\nid = \"broken\"\nname = \"坏的\"\nname_en = \"Broken\"\ndescription = \"引用了不存在的依赖\"\ndescription_en = \"References a missing dependency\"\ntools = [\"demo\"]\ndependencies = [\"nope\"]\n"
                .to_string(),
        );
        let dependencies = (
            "manifests/_dependencies.toml".to_string(),
            "[[dependency]]\nid = \"ok\"\nname = \"依赖\"\nname_en = \"Dependency\"\necosystem = \"maven\"\nurl = \"https://example.com\"\nsnippet = \"<dependency></dependency>\"\n"
                .to_string(),
        );
        let err = Registry::build(
            sources,
            empty("manifests/_managers.toml"),
            stacks,
            dependencies,
            empty("manifests/_ai-tools.toml"),
            Platform::Macos,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, KnowledgeError::Invalid { .. }), "{err}");
    }

    #[test]
    fn another_platform_manifest_is_not_visible() {
        let sources = vec![
            (
                "manifests/demo.toml".to_string(),
                "demo".to_string(),
                include_str!("../tests/data/demo.toml").to_string(),
                Platform::Macos,
                None,
            ),
            (
                "manifests/linux/apt/demo.toml".to_string(),
                "demo".to_string(),
                include_str!("../tests/data/demo.toml").to_string(),
                Platform::Linux,
                Some(Manager::Apt),
            ),
            (
                "manifests/linux/dnf/demo.toml".to_string(),
                "demo".to_string(),
                include_str!("../tests/data/demo.toml").to_string(),
                Platform::Linux,
                Some(Manager::Dnf),
            ),
        ];
        let registry = Registry::build(
            sources,
            empty("manifests/_managers.toml"),
            empty("manifests/_stacks.toml"),
            empty("manifests/_dependencies.toml"),
            empty("manifests/_ai-tools.toml"),
            Platform::Linux,
            Some(Manager::Apt),
        )
        .unwrap();
        assert!(registry.manifest("demo").is_some());
        // 跨平台同 id 不算重复，技术栈也只要求「某个平台存在」。
        assert_eq!(registry.known_ids().count(), 1);
    }

    #[test]
    fn linux_manifests_load_for_the_selected_package_manager() {
        let apt = Registry::load_for_manager(
            &repo_manifests(),
            Platform::Linux,
            Some(Manager::Apt),
        )
        .unwrap();
        let git = apt.manifest("git").expect("Linux/apt 里应该有 git");
        assert_eq!(git.install.manager, Manager::Apt);
        assert_eq!(
            git.install.argv.program.as_str(),
            "pkexec"
        );

        let dnf = Registry::load_for_manager(
            &repo_manifests(),
            Platform::Linux,
            Some(Manager::Dnf),
        )
        .unwrap();
        let git = dnf.manifest("git").expect("Linux/dnf 里应该有 git");
        assert_eq!(git.install.manager, Manager::Dnf);
        assert_eq!(git.install.versions[0].formula, "git");

        // macOS 的 git 用 Homebrew，三套清单互不混用。
        let macos = Registry::load_for(&repo_manifests(), Platform::Macos).unwrap();
        assert_eq!(
            macos.manifest("git").unwrap().install.manager,
            Manager::Homebrew
        );
        // 技术栈引用校验用全部平台的 id。
        assert!(dnf.known_ids().any(|id| id == "mysql"));
    }

    #[test]
    fn missing_reserved_files_are_reported() {
        let dir = std::env::temp_dir().join("envpilot-registry-missing");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let err = Registry::load_from_dir(&dir).unwrap_err();
        assert!(matches!(err, KnowledgeError::Missing(_)), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
