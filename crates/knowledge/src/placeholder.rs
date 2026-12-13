use std::collections::BTreeMap;

use envpilot_os::Command;
use thiserror::Error;

/// manifest 模板里允许出现的占位符。命令和路径只能引用这些值，
/// 其余内容必须是仓库里写死的字面量。
pub const ALLOWED: &[&str] = &[
    "binary",
    "brew_prefix",
    "formula",
    "home",
    "service",
    "tmp",
    "version",
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlaceholderError {
    #[error("占位符 {{{0}}} 不在允许列表里")]
    Unknown(String),
    #[error("占位符 {{{0}}} 在当前上下文里没有值")]
    Missing(String),
    #[error("花括号不配对：{0}")]
    Unbalanced(String),
}

/// 列出模板用到的占位符，同时校验语法和名字。`{{`、`}}` 是字面花括号。
pub fn scan(template: &str) -> Result<Vec<String>, PlaceholderError> {
    let mut names: Vec<String> = Vec::new();
    let mut rest = template;
    while let Some(pos) = rest.find(['{', '}']) {
        let tail = &rest[pos..];
        let brace = tail.chars().next().expect("find 给出的位置一定是字符边界");
        let after = &tail[brace.len_utf8()..];
        if after.starts_with(brace) {
            rest = &after[brace.len_utf8()..];
            continue;
        }
        if brace == '}' {
            return Err(PlaceholderError::Unbalanced(template.to_string()));
        }
        let end = after
            .find('}')
            .ok_or_else(|| PlaceholderError::Unbalanced(template.to_string()))?;
        let name = &after[..end];
        if !ALLOWED.contains(&name) {
            return Err(PlaceholderError::Unknown(name.to_string()));
        }
        if !names.iter().any(|seen| seen == name) {
            names.push(name.to_string());
        }
        rest = &after[end + 1..];
    }
    Ok(names)
}

/// 把模板里的占位符换成 `vars` 里的值。替换发生在单个 argv 元素内部，
/// 不经过 shell，所以值里带空格或分号也只是普通字符。
pub fn expand(template: &str, vars: &BTreeMap<String, String>) -> Result<String, PlaceholderError> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(pos) = rest.find(['{', '}']) {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let brace = tail.chars().next().expect("find 给出的位置一定是字符边界");
        let after = &tail[brace.len_utf8()..];
        if after.starts_with(brace) {
            out.push(brace);
            rest = &after[brace.len_utf8()..];
            continue;
        }
        if brace == '}' {
            return Err(PlaceholderError::Unbalanced(template.to_string()));
        }
        let end = after
            .find('}')
            .ok_or_else(|| PlaceholderError::Unbalanced(template.to_string()))?;
        let name = &after[..end];
        if !ALLOWED.contains(&name) {
            return Err(PlaceholderError::Unknown(name.to_string()));
        }
        let value = vars
            .get(name)
            .ok_or_else(|| PlaceholderError::Missing(name.to_string()))?;
        out.push_str(value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// 逐个元素展开一条命令。
pub fn expand_command(
    command: &Command,
    vars: &BTreeMap<String, String>,
) -> Result<Command, PlaceholderError> {
    Ok(Command {
        program: expand(&command.program, vars)?,
        args: command
            .args
            .iter()
            .map(|arg| expand(arg, vars))
            .collect::<Result<Vec<_>, _>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("binary".to_string(), "/opt/homebrew/bin/python3".to_string()),
            ("tmp".to_string(), "/tmp/envpilot-1".to_string()),
        ])
    }

    #[test]
    fn scans_known_placeholders_once_each() {
        assert_eq!(scan("{binary} -c {tmp}/x {binary}"), Ok(vec!["binary".into(), "tmp".into()]));
    }

    #[test]
    fn rejects_unknown_and_unbalanced() {
        assert_eq!(scan("{cmd}"), Err(PlaceholderError::Unknown("cmd".into())));
        assert_eq!(scan("{binary"), Err(PlaceholderError::Unbalanced("{binary".into())));
        assert_eq!(scan("a}b"), Err(PlaceholderError::Unbalanced("a}b".into())));
    }

    #[test]
    fn expands_values_without_shell_semantics() {
        let expanded = expand("{binary} {tmp}/venv", &vars()).unwrap();
        assert_eq!(expanded, "/opt/homebrew/bin/python3 /tmp/envpilot-1/venv");
    }

    #[test]
    fn keeps_escaped_braces_literal() {
        assert_eq!(expand("{{ok}}", &vars()).unwrap(), "{ok}");
    }

    #[test]
    fn missing_value_is_an_error() {
        assert_eq!(
            expand("{formula}", &vars()),
            Err(PlaceholderError::Missing("formula".into()))
        );
    }

    #[test]
    fn expands_each_argv_element_separately() {
        let command = Command::new("{binary}", ["-c", "print('ok')"]);
        let expanded = expand_command(&command, &vars()).unwrap();
        assert_eq!(expanded.program, "/opt/homebrew/bin/python3");
        assert_eq!(expanded.args, vec!["-c", "print('ok')"]);
    }
}
