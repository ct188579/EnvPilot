use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::placeholder;

/// 规则都没命中时记成的来源。
pub const UNKNOWN_MANAGER: &str = "手动安装";

/// Homebrew 的目录布局：真实文件落在 `{prefix}/Cellar/<formula>/…` 或
/// `{prefix}/opt/<formula>/…` 时返回它的 formula 名；不在前缀下返回 None。
pub fn homebrew_formula(path: &Path, brew_prefix: &Path) -> Option<String> {
    let relative = path.strip_prefix(brew_prefix).ok()?;
    let mut parts = relative.components();
    match parts.next()?.as_os_str().to_str()? {
        "Cellar" | "opt" => {}
        _ => return None,
    }
    let formula = parts.next()?.as_os_str().to_str()?;
    if formula.is_empty() {
        None
    } else {
        Some(formula.to_string())
    }
}

/// 路径 → 包管理器/来源。按顺序匹配，第一条命中生效。
///
/// 只放与具体软件无关的规则：新增软件不需要改这里。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagerRules {
    #[serde(default, rename = "rule")]
    pub rules: Vec<ManagerRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagerRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    pub manager: String,
}

impl ManagerRules {
    /// 返回这条路径属于哪个包管理器；`vars` 提供 `{brew_prefix}`、`{home}`。
    pub fn manager_of(&self, path: &str, vars: &BTreeMap<String, String>) -> &str {
        for rule in &self.rules {
            let matched = match (&rule.prefix, &rule.contains) {
                (Some(prefix), None) => placeholder::expand(prefix, vars)
                    .is_ok_and(|prefix| path.starts_with(&prefix)),
                (None, Some(contains)) => placeholder::expand(contains, vars)
                    .is_ok_and(|contains| path.contains(&contains)),
                _ => false,
            };
            if matched {
                return &rule.manager;
            }
        }
        UNKNOWN_MANAGER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("brew_prefix".to_string(), "/opt/homebrew".to_string()),
            ("home".to_string(), "/Users/demo".to_string()),
        ])
    }

    #[test]
    fn first_matching_rule_wins() {
        let rules = ManagerRules {
            rules: vec![
                ManagerRule {
                    prefix: Some("{brew_prefix}/".into()),
                    contains: None,
                    manager: "Homebrew".into(),
                },
                ManagerRule {
                    prefix: Some("/usr/bin/".into()),
                    contains: None,
                    manager: "系统自带".into(),
                },
            ],
        };

        assert_eq!(rules.manager_of("/opt/homebrew/bin/uv", &vars()), "Homebrew");
        assert_eq!(rules.manager_of("/usr/bin/git", &vars()), "系统自带");
        assert_eq!(rules.manager_of("/tmp/bin/thing", &vars()), UNKNOWN_MANAGER);
    }

    #[test]
    fn rules_without_a_value_fall_through() {
        let rules = ManagerRules {
            rules: vec![ManagerRule {
                prefix: Some("{brew_prefix}/".into()),
                contains: None,
                manager: "Homebrew".into(),
            }],
        };

        // 没装 Homebrew 时没有 brew_prefix，这条规则直接跳过。
        assert_eq!(rules.manager_of("/opt/homebrew/bin/uv", &BTreeMap::new()), UNKNOWN_MANAGER);
    }

    #[test]
    fn homebrew_layout_yields_the_formula_name() {
        let prefix = Path::new("/opt/homebrew");

        assert_eq!(
            homebrew_formula(Path::new("/opt/homebrew/Cellar/node@24/24.23.0/bin/node"), prefix),
            Some("node@24".into())
        );
        assert_eq!(
            homebrew_formula(Path::new("/opt/homebrew/opt/mysql@9.7/bin/mysql"), prefix),
            Some("mysql@9.7".into())
        );
        // 前缀里的普通路径、别的安装来源、以及前缀本身都认不出 formula。
        assert_eq!(homebrew_formula(Path::new("/opt/homebrew/bin/node"), prefix), None);
        assert_eq!(
            homebrew_formula(Path::new("/usr/local/mysql/bin/mysql"), prefix),
            None
        );
        assert_eq!(homebrew_formula(Path::new("/opt/homebrew/Cellar"), prefix), None);
    }
}
