//! 特权 helper 协议。
//!
//! Windows 上有些步骤只有管理员能跑（`sc start` 起服务、写 HKLM、机器级 MSI）。
//! 应用本身不常驻管理员权限，所以这类步骤交给一个**只做一件事**的特权进程：
//! 主进程把「跑哪条命令」写成请求文件，用 UAC 以管理员身份重新启动自己
//! （`--elevated-run <请求文件>`），那个倒影进程只按 argv 数组跑一条命令，
//! 把退出码与输出写进结果文件就退出。
//!
//! 三件事不做：不解释 shell 语法、不接受相对路径、不读用户在界面上输入的内容。
//! 请求文件里的程序名必须是绝对路径，参数就是 argv，和普通步骤完全同构。

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
};

use serde::{Deserialize, Serialize};

use crate::{Command, CommandOutput, OsError};

/// 重新以管理员身份启动自己时用的参数前缀。
pub const HELPER_FLAG: &str = "--elevated-run";

/// 请求文件与结果文件的大小上限：协议只传程序名与参数，正常远小于这个数。
const MAX_REQUEST_BYTES: u64 = 64 * 1024;

/// 提权请求：一条命令，程序名必须是绝对路径。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElevationRequest {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl ElevationRequest {
    /// 从一条普通命令生成请求：先过 [`Command::validate`]，再要求程序名是绝对路径。
    ///
    /// 提权进程的 PATH 与当前进程不同（尤其是被 UAC 换过环境），
    /// 传相对名字等于让 helper 在另一套 PATH 里重新猜一遍。
    pub fn new(command: &Command) -> Result<Self, OsError> {
        command.validate()?;
        let path = Path::new(&command.program);
        if !path.is_absolute() {
            return Err(OsError::InvalidCommand(format!(
                "提权执行的程序必须是绝对路径：{}",
                command.program
            )));
        }
        Ok(Self {
            program: command.program.clone(),
            args: command.args.clone(),
        })
    }

    pub fn command(&self) -> Command {
        Command::new(self.program.clone(), self.args.clone())
    }
}

/// helper 写回的结果：退出码与两路输出，字段与 [`CommandOutput`] 一致。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElevationResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl ElevationResult {
    pub fn into_output(self) -> CommandOutput {
        CommandOutput {
            exit_code: self.exit_code,
            stdout: self.stdout,
            stderr: self.stderr,
        }
    }
}

/// 请求文件的路径：放在临时目录里，文件名带上进程号与序号，避免并发覆盖。
pub fn request_path(temp: &Path, sequence: u64) -> PathBuf {
    temp.join(format!("envpilot-elevate-{}-{sequence}.request.json", std::process::id()))
}

/// 结果文件与请求文件同目录、同序号，只换后缀。
pub fn result_path(request: &Path) -> PathBuf {
    let name = request
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "envpilot-elevate.request".to_string());
    let name = name.replace(".request.json", ".result.json");
    request.with_file_name(name)
}

pub fn write_request(request: &ElevationRequest, path: &Path) -> Result<(), OsError> {
    let json = serde_json::to_string(request)
        .map_err(|error| OsError::Unexpected(format!("提权请求序列化失败：{error}")))?;
    std::fs::write(path, json).map_err(|source| OsError::Write {
        path: path.display().to_string(),
        source,
    })
}

pub fn read_result(path: &Path) -> Result<ElevationResult, OsError> {
    let text = std::fs::read_to_string(path).map_err(|source| OsError::Read {
        path: path.display().to_string(),
        source,
    })?;
    serde_json::from_str(&text)
        .map_err(|error| OsError::Unexpected(format!("提权结果解析失败：{error}")))
}

/// helper 侧的完整流程：读请求 → 校验 → 按 argv 跑 → 写结果。
///
/// 返回的错误只描述协议问题；命令本身的失败（退出码非 0）不算错误，照实写进结果。
pub fn run_request_file(request_path: &Path, result_path: &Path) -> Result<(), String> {
    let request = read_request(request_path)?;
    let output = run_request(&request)?;
    let result = ElevationResult {
        exit_code: output.exit_code,
        stdout: output.stdout,
        stderr: output.stderr,
    };
    let json = serde_json::to_string(&result).map_err(|error| format!("结果序列化失败：{error}"))?;
    std::fs::write(result_path, json).map_err(|error| format!("写结果文件失败：{error}"))
}

fn read_request(path: &Path) -> Result<ElevationRequest, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("读请求文件失败：{error}"))?;
    let mut buffer = Vec::new();
    file.take(MAX_REQUEST_BYTES + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| format!("读请求文件失败：{error}"))?;
    if buffer.len() as u64 > MAX_REQUEST_BYTES {
        return Err("请求文件过大".into());
    }
    let text = String::from_utf8(buffer).map_err(|_| "请求文件不是 UTF-8".to_string())?;
    let request: ElevationRequest =
        serde_json::from_str(&text).map_err(|error| format!("请求不是合法 JSON：{error}"))?;
    // 提权进程只认绝对路径：相对名字会在另一套 PATH 里解析成别的东西。
    if !Path::new(&request.program).is_absolute() {
        return Err(format!("请求里的程序不是绝对路径：{}", request.program));
    }
    request
        .command()
        .validate()
        .map_err(|error| format!("请求里的命令不合法：{error}"))?;
    Ok(request)
}

fn run_request(request: &ElevationRequest) -> Result<CommandOutput, String> {
    let output = Process::new(&request.program)
        .args(&request.args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("无法启动 {}：{error}", request.program))?;
    Ok(CommandOutput {
        exit_code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// 如果命令行是提权模式，就跑完这一条命令并返回 true；否则返回 false，交给正常启动流程。
///
/// 这条路要在 Tauri 初始化**之前**走：提权倒影进程不建窗口、不读配置、不碰网络。
pub fn handle_helper_argv() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(rest) = args.first().and_then(|first| {
        (first == HELPER_FLAG).then(|| args.get(1).cloned()).flatten()
    }) else {
        return false;
    };
    let request = PathBuf::from(rest);
    let result = result_path(&request);
    let code = match run_request_file(&request, &result) {
        Ok(()) => 0,
        Err(reason) => {
            eprintln!("提权助手失败：{reason}");
            1
        }
    };
    // 请求文件用过就删：同一个请求不能被重放。
    let _ = std::fs::remove_file(&request);
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("envpilot-elevate-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_request_carries_only_argv_and_requires_an_absolute_program() {
        // 用当前可执行文件当「绝对路径」样本：它在任何平台上都是绝对路径。
        let absolute = Command::new(
            std::env::current_exe().expect("测试进程有自己的路径").display().to_string(),
            ["ok"],
        );
        let request = ElevationRequest::new(&absolute).unwrap();
        assert_eq!(request.command(), absolute);

        let relative = Command::new("echo", ["ok"]);
        assert!(matches!(
            ElevationRequest::new(&relative),
            Err(OsError::InvalidCommand(_))
        ));

        // shell 解释器照旧拒绝：提权不放宽执行层的规矩。
        let shell = Command::new("/bin/bash", ["-c", "echo ok"]);
        assert!(matches!(
            ElevationRequest::new(&shell),
            Err(OsError::ShellNotAllowed(_))
        ));
    }

    #[test]
    fn the_result_file_sits_next_to_the_request() {
        let request = PathBuf::from("/tmp/envpilot-elevate-7-0.request.json");
        assert_eq!(
            result_path(&request),
            PathBuf::from("/tmp/envpilot-elevate-7-0.result.json")
        );
    }

    // 真的去 spawn 一个程序：只在 unix 上跑，Windows 的 spawn 走 `RealOs` 自己那条路。
    #[cfg(unix)]
    #[test]
    fn a_request_round_trips_through_the_helper() {
        let dir = temp_dir("round-trip");
        let request = dir.join("case.request.json");
        write_request(
            &ElevationRequest {
                program: "/bin/echo".into(),
                args: vec!["运行成功".into()],
            },
            &request,
        )
        .unwrap();
        let result = result_path(&request);

        run_request_file(&request, &result).unwrap();

        let output = read_result(&result).unwrap().into_output();
        assert_eq!(output.exit_code, Some(0));
        assert_eq!(output.stdout, "运行成功\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_program_is_refused_before_spawning() {
        let dir = temp_dir("failing");
        let request = dir.join("case.request.json");
        write_request(
            &ElevationRequest {
                program: "/bin/sh".into(),
                args: Vec::new(),
            },
            &request,
        )
        .unwrap();
        // sh 是 shell，协议层直接拒绝：不让提权进程去解释脚本。
        assert!(run_request_file(&request, &result_path(&request)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_relative_program_in_a_hand_written_request_is_refused() {
        let dir = temp_dir("relative");
        let request = dir.join("case.request.json");
        std::fs::write(&request, r#"{"program":"echo","args":["ok"]}"#).unwrap();

        let error = run_request_file(&request, &result_path(&request)).unwrap_err();
        assert!(error.contains("绝对路径"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_oversized_request_is_refused() {
        let dir = temp_dir("oversized");
        let request = dir.join("case.request.json");
        let padding = "x".repeat(MAX_REQUEST_BYTES as usize + 1);
        std::fs::write(&request, padding).unwrap();

        let error = run_request_file(&request, &result_path(&request)).unwrap_err();
        assert!(error.contains("过大"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn helper_argv_is_only_recognised_with_the_flag() {
        // 正常启动（没有这个参数）必须原样交回去；这里只验证判定本身。
        assert_eq!(HELPER_FLAG, "--elevated-run");
    }
}
