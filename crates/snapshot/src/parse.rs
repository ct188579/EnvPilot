use envpilot_knowledge::{manifest::Manifest, Stream};
use envpilot_os::CommandOutput;
use regex::Regex;

/// 从探测输出里解析版本号。解析不出来就是解析不出来，不猜。
pub fn parse_version(manifest: &Manifest, output: &CommandOutput) -> Option<String> {
    let text = match manifest.detect.stream {
        Stream::Stdout => output.stdout.as_str(),
        Stream::Stderr => output.stderr.as_str(),
        Stream::Any if output.stdout.trim().is_empty() => output.stderr.as_str(),
        Stream::Any => output.stdout.as_str(),
    };
    let regex = Regex::new(&manifest.detect.parse.pattern).ok()?;
    regex
        .captures(text)?
        .name(&manifest.detect.parse.group)
        .map(|found| found.as_str().to_string())
}

#[cfg(test)]
mod tests {
    use envpilot_knowledge::{Platform, Registry};
    use envpilot_os::CommandOutput;

    use super::*;

    /// 解析规则以 macOS 清单为准，与 CI 跑在哪个系统无关。
    fn registry() -> Registry {
        Registry::embedded_for(Platform::Macos, None).expect("内嵌 manifest 必须能加载")
    }

    fn output(stdout: &str, stderr: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(0),
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    #[test]
    fn reads_the_stream_the_manifest_declares() {
        let registry = registry();
        let java = registry.manifest("java").unwrap();

        assert_eq!(
            parse_version(java, &output("", "openjdk version \"21.0.13.1\" 2026-01-01\n")).as_deref(),
            Some("21.0.13.1")
        );
        assert_eq!(parse_version(java, &output("openjdk version \"21\"", "")), None);
    }

    #[test]
    fn returns_none_when_the_output_does_not_match() {
        let registry = registry();
        let git = registry.manifest("git").unwrap();

        assert_eq!(parse_version(git, &output("git version unknown\n", "")), None);
    }
}
