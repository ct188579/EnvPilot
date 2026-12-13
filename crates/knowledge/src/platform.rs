//! 目标平台。manifest 按平台放在不同目录，加载器只把当前平台的软件交给上层。
//!
//! 约定：`manifests/` 根目录是 macOS 的清单；`manifests/linux/`、`manifests/windows/`
//! 各放对应平台的同名软件。技术栈、项目依赖和 AI 工具目录跨平台共享，只放在根目录。

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    Macos,
    Linux,
    Windows,
}

impl Platform {
    /// 编译目标平台。桌面壳与引擎按同一个平台构建，运行时不需要再判断。
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Macos
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Platform::Macos => "macos",
            Platform::Linux => "linux",
            Platform::Windows => "windows",
        }
    }

    /// `manifests/` 下的子目录名；macOS 用根目录，没有子目录。
    pub fn dir_name(self) -> Option<&'static str> {
        match self {
            Platform::Macos => None,
            Platform::Linux => Some("linux"),
            Platform::Windows => Some("windows"),
        }
    }

    pub fn from_dir_name(name: &str) -> Option<Self> {
        match name {
            "linux" => Some(Platform::Linux),
            "windows" => Some(Platform::Windows),
            "macos" => Some(Platform::Macos),
            _ => None,
        }
    }

    /// `manifests/<dir>` 这条路径属于哪个平台；根目录算 macOS。
    pub fn of_dir(dir: &Path) -> Self {
        dir.file_name()
            .and_then(|name| name.to_str())
            .and_then(Self::from_dir_name)
            .unwrap_or(Platform::Macos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn platform_ids_match_their_directories() {
        assert_eq!(Platform::Macos.id(), "macos");
        assert_eq!(Platform::Linux.id(), "linux");
        assert_eq!(Platform::Windows.id(), "windows");
        assert_eq!(Platform::Macos.dir_name(), None);
        assert_eq!(Platform::Linux.dir_name(), Some("linux"));
        assert_eq!(
            Platform::from_dir_name("windows"),
            Some(Platform::Windows)
        );
        assert_eq!(Platform::from_dir_name("dragonfly"), None);
    }

    #[test]
    fn the_root_manifests_directory_is_macos() {
        assert_eq!(Platform::of_dir(&PathBuf::from("/repo/manifests")), Platform::Macos);
        assert_eq!(
            Platform::of_dir(&PathBuf::from("/repo/manifests/linux")),
            Platform::Linux
        );
    }
}
