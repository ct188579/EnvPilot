//! AI 环境探测：PyTorch、Ollama 与 GPU 加速。
//!
//! 只读探测，和系统信息一样不经过模型；每条结论都带证据（哪条命令、哪段输出）。
//! 这些不是可安装的软件（v1 安装器只有 Homebrew formula），所以不放 manifest。

use std::path::{Path, PathBuf};

use envpilot_evidence::{Evidence, EvidenceKind};
use envpilot_knowledge::Platform;
use envpilot_os::{Command, CommandOutput, Os};
use serde::{Deserialize, Serialize};

use crate::model::Snapshot;

/// 一次探测的结论状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeState {
    /// 没找到能探测的东西：没装。
    Absent,
    /// 探测跑通，结论可信。
    Ready,
    /// 找到了但探测失败；原因在 error 里。
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiEnvironment {
    /// 跑 PyTorch 探测用的解释器：快照里 Python 的真实解析路径。
    pub python: Option<PathBuf>,
    /// 硬件 GPU，来自 system_profiler。
    pub gpu: Option<String>,
    pub pytorch: PytorchProbe,
    pub ollama: OllamaProbe,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PytorchProbe {
    pub state: ProbeState,
    pub version: Option<String>,
    /// 只有装好 PyTorch 才有能力结论；没装就是 None，不猜。
    pub cuda: Option<bool>,
    pub mps: Option<bool>,
    pub evidence: Vec<Evidence>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaProbe {
    pub state: ProbeState,
    pub path: Option<PathBuf>,
    /// 在不在 PATH；官方 .app 装出来的二进制常常不在。
    pub on_path: bool,
    pub version: Option<String>,
    /// `ollama list` 能不能连上本机服务。
    pub daemon: bool,
    /// 本机已经拉下来的模型。
    pub models: Vec<String>,
    pub evidence: Vec<Evidence>,
    pub error: Option<String>,
}

/// 能力探测脚本：真调 `torch.cuda.is_available()` / `mps.is_available()`，
/// 只看 `--version` 不算通过。整段作为一个 argv 传给解释器，不经过 shell。
const PYTORCH_SCRIPT: &str = "import json, torch; mps = getattr(getattr(torch, \"backends\", None), \"mps\", None); print(json.dumps({\"version\": torch.__version__, \"cuda\": bool(torch.cuda.is_available()), \"mps\": bool(mps and mps.is_available())}))";

/// 官方 .app 里的命令行不在 PATH，靠这个位置兜底，避免把「装了」误报成「未安装」。
const OLLAMA_APP_BUNDLE: &str = "/Applications/Ollama.app/Contents/Resources/ollama";

/// 三个平台上「官方安装包装出来、但不写进 PATH」的位置。
///
/// Windows 的安装器把 `ollama.exe` 放在 `%LOCALAPPDATA%\Programs\Ollama`，不碰用户 PATH；
/// Linux 的官方脚本装到 `/usr/local/bin`，一般都在 PATH 里，列出来只是为了兜底。
fn fallback_paths(platform: Platform, local_app_data: Option<&str>) -> Vec<PathBuf> {
    match platform {
        Platform::Macos => vec![PathBuf::from(OLLAMA_APP_BUNDLE)],
        Platform::Windows => local_app_data
            .map(|dir| {
                PathBuf::from(dir)
                    .join("Programs")
                    .join("Ollama")
                    .join("ollama.exe")
            })
            .into_iter()
            .collect(),
        Platform::Linux => vec![
            PathBuf::from("/usr/local/bin/ollama"),
            PathBuf::from("/usr/bin/ollama"),
        ],
    }
}

#[derive(Debug, Deserialize)]
struct PytorchReply {
    version: String,
    cuda: bool,
    mps: bool,
}

/// 一次 AI 环境探测：只跑只读命令，不写任何文件。
pub fn probe(os: &dyn Os, snapshot: &Snapshot) -> AiEnvironment {
    let home = os.home_dir();
    let home = home.as_deref().and_then(Path::to_str);
    let python = snapshot
        .tools
        .iter()
        .find(|tool| tool.id == "python")
        .and_then(|tool| tool.resolved_path.clone());

    AiEnvironment {
        pytorch: probe_pytorch(os, python.as_deref(), home),
        ollama: probe_ollama(os, home, Platform::current()),
        python,
        gpu: snapshot.system.gpu.clone(),
    }
}

impl PytorchProbe {
    fn failed(reason: String, evidence: Vec<Evidence>) -> Self {
        Self {
            state: ProbeState::Error,
            version: None,
            cuda: None,
            mps: None,
            evidence,
            error: Some(reason),
        }
    }
}

fn probe_pytorch(os: &dyn Os, python: Option<&Path>, home: Option<&str>) -> PytorchProbe {
    let Some(python) = python else {
        return PytorchProbe {
            state: ProbeState::Absent,
            version: None,
            cuda: None,
            mps: None,
            evidence: vec![Evidence::new(
                EvidenceKind::Snapshot,
                "快照：python",
                "解析路径：无",
                home,
            )],
            error: Some("没找到 Python，无从探测 PyTorch".to_string()),
        };
    };

    let command = Command::new(python.to_string_lossy().into_owned(), ["-c", PYTORCH_SCRIPT]);
    let Ok(output) = os.run(&command) else {
        return PytorchProbe::failed(format!("{} 跑不起来", command_line(&command)), Vec::new());
    };
    let evidence = vec![Evidence::command(command_line(&command), &output, home)];

    if output.success() {
        return match parse_pytorch(&output.stdout) {
            Some(reply) => PytorchProbe {
                state: ProbeState::Ready,
                version: Some(reply.version),
                cuda: Some(reply.cuda),
                mps: Some(reply.mps),
                evidence,
                error: None,
            },
            None => PytorchProbe::failed("探测跑完了，但输出不是预期的 JSON".to_string(), evidence),
        };
    }

    // 只有解释器明确说「没有 torch」才算没装；缺依赖、崩溃都算探测失败。
    if output.stderr.contains("No module named 'torch'") {
        PytorchProbe {
            state: ProbeState::Absent,
            version: None,
            cuda: None,
            mps: None,
            evidence,
            error: None,
        }
    } else {
        PytorchProbe::failed(first_line(&output), evidence)
    }
}

/// 脚本只打印一行 JSON；取最后一行非空输出解析。
fn parse_pytorch(stdout: &str) -> Option<PytorchReply> {
    let line = stdout.lines().rev().find(|line| !line.trim().is_empty())?;
    serde_json::from_str(line.trim()).ok()
}

/// 平台作为参数传入：真机上取 [`Platform::current`]，测试里可以指定任意平台。
fn probe_ollama(os: &dyn Os, home: Option<&str>, platform: Platform) -> OllamaProbe {
    let on_path = os.which("ollama").into_iter().next();
    let path = match &on_path {
        Some(path) => Some(path.clone()),
        None => {
            let local_app_data = os.env_var("LOCALAPPDATA");
            fallback_paths(platform, local_app_data.as_deref())
                .into_iter()
                .find(|candidate| os.is_executable(candidate))
        }
    };
    let Some(path) = path else {
        return OllamaProbe {
            state: ProbeState::Absent,
            path: None,
            on_path: false,
            version: None,
            daemon: false,
            models: Vec::new(),
            evidence: Vec::new(),
            error: None,
        };
    };
    let on_path = on_path.is_some();

    let program = path.to_string_lossy().into_owned();
    let mut evidence = Vec::new();

    let version_command = Command::new(program.clone(), ["--version"]);
    let version = match os.run(&version_command) {
        Ok(output) => {
            evidence.push(Evidence::command(
                command_line(&version_command),
                &output,
                home,
            ));
            parse_ollama_version(&output.stdout)
        }
        Err(_) => None,
    };

    // `ollama list` 要连上本机服务才算真的能用，版本号不算。
    let list_command = Command::new(program, ["list"]);
    match os.run(&list_command) {
        Ok(output) => {
            evidence.push(Evidence::command(command_line(&list_command), &output, home));
            if output.success() {
                OllamaProbe {
                    state: ProbeState::Ready,
                    path: Some(path),
                    on_path,
                    version,
                    daemon: true,
                    models: parse_models(&output.stdout),
                    evidence,
                    error: None,
                }
            } else {
                OllamaProbe {
                    state: ProbeState::Error,
                    path: Some(path),
                    on_path,
                    version,
                    daemon: false,
                    models: Vec::new(),
                    evidence,
                    error: Some(first_line(&output)),
                }
            }
        }
        Err(err) => OllamaProbe {
            state: ProbeState::Error,
            path: Some(path),
            on_path,
            version,
            daemon: false,
            models: Vec::new(),
            evidence,
            error: Some(err.to_string()),
        },
    }
}

/// `ollama version is 0.5.4` 或 `ollama version 0.1.32`：取最后一个词，必须以数字开头。
fn parse_ollama_version(stdout: &str) -> Option<String> {
    let line = stdout.lines().find(|line| !line.trim().is_empty())?;
    let token = line.split_whitespace().last()?;
    token
        .starts_with(|c: char| c.is_ascii_digit())
        .then(|| token.to_string())
}

/// `ollama list` 的表格：跳过 `NAME` 表头，每行第一个词是模型名。
fn parse_models(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "NAME")
        .map(str::to_string)
        .collect()
}

fn command_line(command: &Command) -> String {
    std::iter::once(command.program.as_str())
        .chain(command.args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

fn first_line(output: &CommandOutput) -> String {
    output
        .stderr
        .lines()
        .chain(output.stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| match output.exit_code {
            Some(code) => format!("退出码 {code}"),
            None => "进程被信号终止".to_string(),
        })
}

#[cfg(test)]
mod tests {
    use envpilot_knowledge::Category;
    use envpilot_os::fake::FakeOs;

    use super::*;
    use crate::model::{Health, SystemInfo, ToolSnapshot};

    const PYTHON: &str = "/opt/homebrew/bin/python3";

    fn snapshot(python: Option<&str>, gpu: Option<&str>) -> Snapshot {
        Snapshot {
            system: SystemInfo {
                os: "macos".to_string(),
                os_version: None,
                arch: "aarch64".to_string(),
                cpu: None,
                gpu: gpu.map(str::to_string),
                memory_bytes: None,
                disk_total_bytes: None,
                disk_free_bytes: None,
                homebrew_prefix: None,
            },
            tools: python
                .map(|path| ToolSnapshot {
                    id: "python".to_string(),
                    name: "Python".to_string(),
                    name_en: "Python".to_string(),
                    category: Category::Language,
                    version: Some("3.15.2".to_string()),
                    resolved_path: Some(PathBuf::from(path)),
                    real_path: Some(PathBuf::from(path)),
                    manager: Some("Homebrew".to_string()),
                    on_path: true,
                    health: Health::Ok,
                    shadowed_by: None,
                    note: None,
                    candidates: Vec::new(),
                })
                .into_iter()
                .collect(),
        }
    }

    fn ok(stdout: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(0),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    fn failed(stdout: &str, stderr: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(1),
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        }
    }

    fn pytorch_command() -> Command {
        Command::new(PYTHON, ["-c", PYTORCH_SCRIPT])
    }

    #[test]
    fn pytorch_absent_comes_from_a_real_traceback() {
        // 本机（没装 torch）真实跑出来的输出，原样回放。
        let traceback = format!(
            "Traceback (most recent call last):\n  File \"<string>\", line 1, in <module>\n    {PYTORCH_SCRIPT}\n    ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^\nModuleNotFoundError: No module named 'torch'\n"
        );
        let os = FakeOs::new();
        os.on(pytorch_command(), failed("", &traceback));

        let ai = probe(&os, &snapshot(Some(PYTHON), None));

        assert_eq!(ai.pytorch.state, ProbeState::Absent);
        assert_eq!(ai.pytorch.version, None);
        assert_eq!(ai.pytorch.cuda, None, "没装就不能给加速结论");
        assert_eq!(ai.pytorch.mps, None);
        assert_eq!(ai.pytorch.evidence.len(), 1);
        assert!(ai.pytorch.evidence[0].excerpt.contains("No module named 'torch'"));
    }

    #[test]
    fn pytorch_ready_reports_version_and_acceleration() {
        let os = FakeOs::new();
        os.on(
            pytorch_command(),
            ok("{\"version\": \"2.5.1\", \"cuda\": false, \"mps\": true}\n"),
        );

        let ai = probe(&os, &snapshot(Some(PYTHON), None));

        assert_eq!(ai.pytorch.state, ProbeState::Ready);
        assert_eq!(ai.pytorch.version.as_deref(), Some("2.5.1"));
        assert_eq!(ai.pytorch.cuda, Some(false));
        assert_eq!(ai.pytorch.mps, Some(true));
        assert!(ai.pytorch.error.is_none());
    }

    #[test]
    fn a_broken_pytorch_is_an_error_not_absent() {
        let os = FakeOs::new();
        os.on(
            pytorch_command(),
            failed(
                "",
                "Traceback (most recent call last):\nModuleNotFoundError: No module named 'typing_extensions'\n",
            ),
        );

        let ai = probe(&os, &snapshot(Some(PYTHON), None));

        assert_eq!(ai.pytorch.state, ProbeState::Error);
        assert_eq!(
            ai.pytorch.error.as_deref(),
            Some("Traceback (most recent call last):")
        );
        assert!(ai.pytorch.evidence[0].excerpt.contains("typing_extensions"));
    }

    #[test]
    fn without_python_nothing_runs_and_the_snapshot_is_the_evidence() {
        let os = FakeOs::new();

        let ai = probe(&os, &snapshot(None, None));

        assert_eq!(ai.python, None);
        assert_eq!(ai.pytorch.state, ProbeState::Absent);
        assert!(ai.pytorch.error.unwrap().contains("没找到 Python"));
        assert_eq!(ai.pytorch.evidence[0].kind, EvidenceKind::Snapshot);
        assert!(os.calls().is_empty(), "没装 Python 就不该跑任何命令");
    }

    // 假适配器用宿主分隔符拼路径：这几条回放的是 unix 安装位置（含 Windows 兜底路径的
    // 逻辑本身），只在 unix 上跑，Windows 上会因 `/usr/local/bin\ollama` 对不上注册的命令。
    #[cfg(unix)]
    #[test]
    fn ollama_ready_lists_models_and_the_daemon() {
        let os = FakeOs::new();
        os.with_path_dirs(["/usr/local/bin"])
            .with_executable("/usr/local/bin/ollama")
            .on(
                Command::new("/usr/local/bin/ollama", ["--version"]),
                ok("ollama version is 0.5.4\n"),
            )
            .on(
                Command::new("/usr/local/bin/ollama", ["list"]),
                ok("NAME            ID              SIZE      MODIFIED\nllama3.2:latest a80c4f9178d2    2.0 GB    3 weeks ago\nqwen2.5:7b     845dbda0ea48    4.7 GB    2 days ago\n"),
            );

        let ai = probe(&os, &snapshot(None, None));

        assert_eq!(ai.ollama.state, ProbeState::Ready);
        assert_eq!(ai.ollama.path.as_deref(), Some(Path::new("/usr/local/bin/ollama")));
        assert!(ai.ollama.on_path);
        assert_eq!(ai.ollama.version.as_deref(), Some("0.5.4"));
        assert!(ai.ollama.daemon);
        assert_eq!(ai.ollama.models, vec!["llama3.2:latest", "qwen2.5:7b"]);
        assert_eq!(ai.ollama.evidence.len(), 2);
    }

    #[test]
    fn ollama_inside_the_app_bundle_is_found_and_flagged_off_path() {
        let os = FakeOs::new();
        os.with_executable(OLLAMA_APP_BUNDLE)
            .on(
                Command::new(OLLAMA_APP_BUNDLE, ["--version"]),
                ok("ollama version is 0.5.4\n"),
            )
            .on(
                Command::new(OLLAMA_APP_BUNDLE, ["list"]),
                ok("NAME    ID    SIZE    MODIFIED\n"),
            );

        // 直接指定 macOS：这条断言不该受 CI 跑在哪个平台影响。
        let ollama = probe_ollama(&os, None, Platform::Macos);

        assert_eq!(ollama.state, ProbeState::Ready);
        assert!(!ollama.on_path, "装在 .app 里就不在 PATH");
        assert!(ollama.models.is_empty());
    }

    #[test]
    fn ollama_installed_by_the_windows_installer_is_found_off_path() {
        // Windows 安装器把 ollama.exe 放在 %LOCALAPPDATA%\Programs\Ollama，不写用户 PATH。
        let exe = Path::new("C:/Users/me/AppData/Local")
            .join("Programs")
            .join("Ollama")
            .join("ollama.exe");
        let program = exe.to_string_lossy().into_owned();
        let os = FakeOs::new();
        os.with_env("LOCALAPPDATA", "C:/Users/me/AppData/Local")
            .with_executable(exe.clone())
            .on(
                Command::new(program.clone(), ["--version"]),
                ok("ollama version is 0.5.4\n"),
            )
            .on(
                Command::new(program, ["list"]),
                ok("NAME    ID    SIZE    MODIFIED\n"),
            );

        let ollama = probe_ollama(&os, None, Platform::Windows);

        assert_eq!(ollama.state, ProbeState::Ready);
        assert_eq!(ollama.path.as_deref(), Some(exe.as_path()));
        assert!(!ollama.on_path, "官方安装器不写 PATH");
    }

    #[cfg(unix)]
    #[test]
    fn ollama_fallback_locations_differ_per_platform() {
        // macOS 只有 .app 那一个位置。
        assert_eq!(
            fallback_paths(Platform::Macos, Some("C:/Users/me/AppData/Local")),
            vec![PathBuf::from(OLLAMA_APP_BUNDLE)]
        );

        // Windows 的官方安装器不写 PATH：LOCALAPPDATA 下的 Programs\Ollama 才是它。
        let windows = fallback_paths(Platform::Windows, Some("C:/Users/me/AppData/Local"));
        assert_eq!(windows.len(), 1);
        assert_eq!(
            windows[0].file_name().and_then(|name| name.to_str()),
            Some("ollama.exe")
        );
        assert!(
            windows[0].to_string_lossy().ends_with("Programs/Ollama/ollama.exe"),
            "{}",
            windows[0].display()
        );
        // 读不到 LOCALAPPDATA 就不猜位置，宁可当没装。
        assert!(fallback_paths(Platform::Windows, None).is_empty());

        // Linux 的官方脚本装在 /usr/local/bin，列出来只是兜底。
        assert_eq!(
            fallback_paths(Platform::Linux, None),
            vec![
                PathBuf::from("/usr/local/bin/ollama"),
                PathBuf::from("/usr/bin/ollama")
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn ollama_without_a_daemon_is_an_error() {
        let os = FakeOs::new();
        os.with_path_dirs(["/usr/local/bin"])
            .with_executable("/usr/local/bin/ollama")
            .on(
                Command::new("/usr/local/bin/ollama", ["--version"]),
                ok("ollama version is 0.5.4\n"),
            )
            .on(
                Command::new("/usr/local/bin/ollama", ["list"]),
                failed("", "Error: could not connect to ollama app, is it running?\n"),
            );

        let ai = probe(&os, &snapshot(None, None));

        assert_eq!(ai.ollama.state, ProbeState::Error);
        assert!(!ai.ollama.daemon);
        assert!(ai.ollama.models.is_empty());
        assert!(ai.ollama.error.unwrap().contains("could not connect"));
    }

    #[test]
    fn ollama_absent_runs_nothing() {
        let os = FakeOs::new();

        let ai = probe(&os, &snapshot(None, None));

        assert_eq!(ai.ollama.state, ProbeState::Absent);
        assert_eq!(ai.ollama.path, None);
        assert!(ai.ollama.evidence.is_empty());
        assert!(os.calls().is_empty());
    }

    #[test]
    fn gpu_comes_from_the_snapshot() {
        let os = FakeOs::new();

        let ai = probe(&os, &snapshot(None, Some("Apple M1 Pro")));

        assert_eq!(ai.gpu.as_deref(), Some("Apple M1 Pro"));
    }

    #[cfg(unix)]
    #[test]
    fn evidence_redacts_the_home_directory() {
        let os = FakeOs::new();
        os.with_home("/Users/demo")
            .with_path_dirs(["/Users/demo/bin"])
            .with_executable("/Users/demo/bin/ollama")
            .on(
                Command::new("/Users/demo/bin/ollama", ["--version"]),
                ok("ollama version is 0.5.4\n"),
            )
            .on(
                Command::new("/Users/demo/bin/ollama", ["list"]),
                ok("NAME    ID    SIZE    MODIFIED\n"),
            );

        let ai = probe(&os, &snapshot(None, None));

        let source = &ai.ollama.evidence[0].source;
        assert!(!source.contains("/Users/demo"), "{source}");
        assert!(source.contains("~/bin/ollama"), "{source}");
    }
}
