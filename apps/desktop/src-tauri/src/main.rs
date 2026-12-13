//! 桌面壳：把引擎扫出来的环境交给前端，自己不做任何判断。

use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock,
};

use envpilot_diagnose::{diagnose, Diagnosis, Playbooks};
use envpilot_executor::RunEvent;
use envpilot_knowledge::{Platform, Registry};
use envpilot_os::{Os, RealOs};
use envpilot_planner::PlanContext;
use envpilot_snapshot::ai::{self, AiEnvironment};
use envpilot_snapshot::{catalog, health_score, scan, Catalog, HealthScore, Snapshot};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

mod execute;
mod history;
mod model_config;
mod rescue;
mod runs;

/// 前端启动时读的一份环境：真实快照 + 软件目录 + 带证据的诊断 + AI 环境探测 + 健康度与扫描历史。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Environment {
    snapshot: Snapshot,
    catalog: Catalog,
    diagnoses: Vec<Diagnosis>,
    ai: AiEnvironment,
    health: HealthScore,
    history: Vec<history::ScanRecord>,
    /// 历史读写失败的原因；失败时 history 为空，不编数据。
    history_error: Option<String>,
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let platform = Platform::current();
        Registry::embedded_for(platform, system_package_manager(platform))
            .expect("内嵌 manifest 必须能加载")
    })
}

/// Linux 上按实际存在的包管理器选择清单：Debian 系 apt，Fedora/RHEL 系 dnf。
/// macOS 用 Homebrew，Windows 用 winget，不需要额外探测。
fn system_package_manager(platform: Platform) -> Option<envpilot_knowledge::Manager> {
    match platform {
        Platform::Linux => {
            let os = RealOs;
            if !os.which("apt-get").is_empty() {
                Some(envpilot_knowledge::Manager::Apt)
            } else if !os.which("dnf").is_empty() {
                Some(envpilot_knowledge::Manager::Dnf)
            } else {
                None
            }
        }
        Platform::Windows => Some(envpilot_knowledge::Manager::Winget),
        Platform::Macos => None,
    }
}

fn playbooks() -> &'static Playbooks {
    static PLAYBOOKS: OnceLock<Playbooks> = OnceLock::new();
    PLAYBOOKS.get_or_init(|| {
        let playbooks = Playbooks::embedded().expect("内嵌 playbook 必须能加载");
        playbooks
            .validate(registry())
            .expect("playbook 只能引用已有的 manifest");
        playbooks
    })
}

fn environment_with(os: &dyn Os, history_dir: Option<&Path>) -> Environment {
    let registry = registry();
    let snapshot = scan(os, registry);
    let catalog = catalog(registry, &snapshot);
    let home = os.home_dir();
    let home = home.as_deref().and_then(|path| path.to_str()).map(str::to_string);
    let diagnoses = diagnose(&snapshot, playbooks(), home.as_deref());
    let ai = ai::probe(os, &snapshot);
    let health = health_score(&snapshot);

    let record = history::ScanRecord {
        at: now_millis(),
        score: health.score,
    };
    let (history, history_error) = match history_dir {
        Some(dir) => match history::append(dir, record) {
            Ok(records) => (records, None),
            Err(err) => (Vec::new(), Some(err)),
        },
        None => (Vec::new(), None),
    };

    Environment {
        snapshot,
        catalog,
        diagnoses,
        ai,
        health,
        history,
        history_error,
    }
}

/// 扫描要跑一批探测命令，放到阻塞线程池里，不卡住界面。
#[tauri::command(rename_all = "snake_case")]
async fn read_environment(app: AppHandle) -> Result<Environment, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = config_dir(&app)?;
        Ok(environment_with(&RealOs, Some(&dir)))
    })
    .await
    .map_err(|err| err.to_string())?
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|err| err.to_string())
}

/// 一次执行尝试的结果；`record_error` 非空表示这次尝试没写进任务记录。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExecuteOutput {
    execution: execute::ExecutionView,
    record_error: Option<String>,
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

#[tauri::command(rename_all = "snake_case")]
fn read_models(app: AppHandle) -> Result<Vec<model_config::ModelView>, String> {
    model_config::views(&config_dir(&app)?)
}

#[tauri::command(rename_all = "snake_case")]
fn save_model(
    app: AppHandle,
    input: model_config::SaveModelInput,
) -> Result<model_config::ModelView, String> {
    model_config::add(&config_dir(&app)?, input)
}

#[tauri::command(rename_all = "snake_case")]
fn delete_model(app: AppHandle, id: String) -> Result<(), String> {
    model_config::remove(&config_dir(&app)?, &id)
}

/// 说一句话（可带截图）→ 模型选 manifest 标识或诊断意图 → 计划 / 诊断结论。只返回结果，不执行。
/// `model_id` 为空时按设置里的顺序挑：优先有 Key 的，其次本机端点。
#[tauri::command(rename_all = "snake_case")]
async fn interpret_request(
    app: AppHandle,
    request: String,
    model_id: Option<String>,
    images: Option<Vec<envpilot_model::ChatImage>>,
) -> Result<rescue::InterpretOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let request = request.trim();
        if request.is_empty() {
            return Err("先说一句话".to_string());
        }
        let (chat, snapshot, context) = rescue_ready(&app, model_id.as_deref())?;
        let images = images.unwrap_or_default();
        rescue::interpret_and_plan_with_images(
            request,
            &images,
            registry(),
            playbooks(),
            &snapshot,
            &context,
            &chat,
        )
    })
    .await
    .map_err(|err| err.to_string())?
}

/// 救援命令共用：选好模型、扫一次快照、整理 planner 上下文。
fn rescue_ready(
    app: &AppHandle,
    preferred_model: Option<&str>,
) -> Result<(envpilot_model::OpenAiChat, Snapshot, PlanContext), String> {
    let models = model_config::load(&config_dir(app)?)?;
    let model = rescue::choose_model(&models, preferred_model, |candidate| {
        envpilot_model::load_api_key(&candidate.id)
            .map(|key| key.is_some())
            .unwrap_or(false)
    })?;
    let api_key = envpilot_model::load_api_key(&model.id)
        .map_err(|err| err.to_string())?
        .unwrap_or_default();
    let chat = rescue::chat_for(model, api_key);
    let snapshot = scan(&RealOs, registry());
    let context = rescue::plan_context(&snapshot, &RealOs)?;
    Ok((chat, snapshot, context))
}

/// 执行失败后，让模型从已审核 playbook 里选一条，并按它出修复计划；不执行。
#[tauri::command(rename_all = "snake_case")]
async fn explain_failure(
    app: AppHandle,
    input: rescue::FailureInput,
) -> Result<rescue::FailureExplanation, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (chat, snapshot, context) = rescue_ready(&app, None)?;
        rescue::explain_failure(&input, registry(), playbooks(), &snapshot, &context, &chat)
    })
    .await
    .map_err(|err| err.to_string())?
}

/// 按 manifest 标识出计划，不经过模型，也不执行任何命令。
#[tauri::command(rename_all = "snake_case")]
async fn plan_goal(
    action: execute::Action,
    tool: String,
    version: Option<String>,
    playbook: Option<String>,
) -> Result<rescue::PlanView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        plan_with(
            &RealOs,
            action,
            &tool,
            version.as_deref(),
            playbook.as_deref(),
        )
    })
    .await
    .map_err(|err| err.to_string())?
}

fn plan_with(
    os: &dyn Os,
    action: execute::Action,
    tool: &str,
    version: Option<&str>,
    playbook: Option<&str>,
) -> Result<rescue::PlanView, String> {
    let registry = registry();
    let snapshot = scan(os, registry);
    let context = rescue::plan_context(&snapshot, os)?;
    let goal = execute::goal(action, tool, version, playbook)?;
    execute::plan_goal(registry, playbooks(), &snapshot, &context, &goal)
}

/// 同一时间只允许一个计划在跑；取消令牌只对当前这次执行有效。
#[derive(Clone, Default)]
struct ExecutionState {
    current: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

/// 按当前快照重新出计划再执行；需要确认的步骤没拿到确认就一条命令都不跑。
/// 执行期间通过 `execution-progress` 事件回报进度，可被 `cancel_execution` 取消。
#[tauri::command(rename_all = "snake_case")]
async fn execute_plan(
    app: AppHandle,
    state: tauri::State<'_, ExecutionState>,
    input: execute::ExecuteInput,
) -> Result<ExecuteOutput, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let token = Arc::new(AtomicBool::new(false));
        {
            let mut current = state
                .current
                .lock()
                .map_err(|_| "执行状态不可用".to_string())?;
            if current.is_some() {
                return Err("已有计划正在执行，等它结束或先取消".to_string());
            }
            *current = Some(token.clone());
        }

        let result = run_execution(&app, &token, input);

        if let Ok(mut current) = state.current.lock() {
            if current
                .as_ref()
                .is_some_and(|running| Arc::ptr_eq(running, &token))
            {
                *current = None;
            }
        }
        result
    })
    .await
    .map_err(|err| err.to_string())?
}

fn run_execution(
    app: &AppHandle,
    cancel: &AtomicBool,
    input: execute::ExecuteInput,
) -> Result<ExecuteOutput, String> {
    let dir = config_dir(app)?;
    let registry = registry();
    let snapshot = scan(&RealOs, registry);
    let context = rescue::plan_context(&snapshot, &RealOs)?;
    let mut progress = execute::Progress::default();
    let handle = app.clone();
    let mut observe = move |event: RunEvent| {
        let view = progress.update(&event);
        // 前端没监听进度也不影响执行；结果仍由 execute_plan 的返回值给出。
        let _ = handle.emit("execution-progress", view);
    };
    let execution = execute::execute_goal_with(
        &RealOs,
        registry,
        playbooks(),
        &snapshot,
        &context,
        &input,
        cancel,
        &mut observe,
    )?;
    // 记录写不进去也照样返回结果：命令已经跑过，不能用一条日志错误盖住它。
    let record_error = runs::append(&dir, now_millis(), execution.clone()).err();
    Ok(ExecuteOutput {
        execution,
        record_error,
    })
}

/// 取消当前执行：只置位令牌，由执行器杀掉正在跑的子进程并按 journal 回滚。
/// 返回 false 表示现在没有正在执行的计划。
#[tauri::command(rename_all = "snake_case")]
fn cancel_execution(state: tauri::State<'_, ExecutionState>) -> Result<bool, String> {
    let current = state
        .current
        .lock()
        .map_err(|_| "执行状态不可用".to_string())?;
    Ok(match current.as_ref() {
        Some(token) => {
            token.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    })
}

#[tauri::command(rename_all = "snake_case")]
fn read_runs(app: AppHandle) -> Result<Vec<runs::RunRecord>, String> {
    runs::load(&config_dir(&app)?)
}

fn main() {
    // 提权助手模式：被 UAC 以管理员身份重新启动的自己，只跑一条 argv 就退出，
    // 不建窗口、不初始化 Tauri、不读配置。
    if envpilot_os::elevate::handle_helper_argv() {
        return;
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(ExecutionState::default())
        .invoke_handler(tauri::generate_handler![
            read_environment,
            read_models,
            save_model,
            delete_model,
            interpret_request,
            explain_failure,
            plan_goal,
            execute_plan,
            cancel_execution,
            read_runs
        ])
        .run(tauri::generate_context!())
        .expect("启动 EnvPilot 失败");
}

#[cfg(test)]
mod tests {
    use super::*;
    use envpilot_os::{fake::FakeOs, Command, CommandOutput};

    fn output(stdout: &str) -> CommandOutput {
        CommandOutput {
            exit_code: Some(0),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn payload_is_camel_case_for_the_frontend() {
        let os = FakeOs::new();
        os.with_path_dirs(["/usr/bin", "/usr/local/bin"])
            .with_executable("/usr/bin/git")
            .with_executable("/usr/local/mysql/bin/mysql")
            .with_executable("/usr/local/bin/ollama")
            .on(Command::new("sw_vers", ["-productVersion"]), output("15.3\n"))
            .on(
                Command::new("/usr/bin/git", ["--version"]),
                output("git version 2.39.5 (Apple Git-154)\n"),
            )
            .on(
                Command::new("/usr/local/mysql/bin/mysql", ["--version"]),
                output("mysql  Ver 9.7.4 for macos14.0 on arm64 (MySQL Community Server - GPL)\n"),
            )
            .on(
                Command::new("/usr/local/bin/ollama", ["--version"]),
                output("ollama version is 0.5.4\n"),
            )
            .on(
                Command::new("/usr/local/bin/ollama", ["list"]),
                output("NAME            ID              SIZE      MODIFIED\nllama3.2:latest a80c4f9178d2    2.0 GB    3 weeks ago\n"),
            );

        let payload = environment_with(&os, None);
        let json = serde_json::to_value(&payload).expect("环境必须能序列化");

        assert_eq!(json["snapshot"]["system"]["osVersion"], "15.3");
        let git = json["catalog"]["software"]
            .as_array()
            .expect("软件列表")
            .iter()
            .find(|item| item["id"] == "git")
            .expect("目录里应该有 git");
        assert_eq!(git["installedVersion"], "2.39.5");
        assert_eq!(git["health"], "ok");
        assert_eq!(git["nameEn"], "Git");
        assert!(!git["summaryEn"].as_str().unwrap().is_empty());
        assert!(!json["catalog"]["stacks"].as_array().unwrap().is_empty());
        let stack = &json["catalog"]["stacks"][0];
        assert!(!stack["nameEn"].as_str().unwrap().is_empty());
        assert!(!stack["descriptionEn"].as_str().unwrap().is_empty());
        assert!(!json["catalog"]["aiTools"].as_array().unwrap().is_empty());
        let ai_tool = &json["catalog"]["aiTools"][0];
        assert!(!ai_tool["vendorEn"].as_str().unwrap().is_empty());
        assert!(!ai_tool["kindEn"].as_str().unwrap().is_empty());
        assert!(!ai_tool["descriptionEn"].as_str().unwrap().is_empty());

        let diagnoses = json["diagnoses"].as_array().expect("诊断列表");
        assert_eq!(diagnoses.len(), 1, "{diagnoses:?}");
        let mysql = &diagnoses[0];
        assert_eq!(mysql["tool"], "mysql");
        assert_eq!(mysql["symptom"], "off-path");
        assert_eq!(mysql["playbook"], "mysql-off-path");
        assert!(!mysql["titleEn"].as_str().unwrap().is_empty());
        assert!(!mysql["causeEn"].as_str().unwrap().is_empty());
        assert!(!mysql["fixEn"].as_str().unwrap().is_empty());
        let evidence = &mysql["finding"]["evidence"][0];
        assert_eq!(evidence["kind"], "snapshot");
        assert!(evidence["excerpt"]
            .as_str()
            .unwrap()
            .contains("/usr/local/mysql/bin/mysql"));

        assert_eq!(json["ai"]["ollama"]["state"], "ready");
        assert_eq!(json["ai"]["ollama"]["version"], "0.5.4");
        assert_eq!(json["ai"]["ollama"]["daemon"], true);
        assert_eq!(json["ai"]["ollama"]["onPath"], true);
        assert_eq!(json["ai"]["ollama"]["models"][0], "llama3.2:latest");
        assert_eq!(json["ai"]["pytorch"]["state"], "absent");
        assert_eq!(json["ai"]["pytorch"]["cuda"], serde_json::Value::Null);

        // git 正常、mysql 有隐患、其余未安装：正常记满分、有隐患记一半。
        assert_eq!(json["health"]["ok"], 1);
        assert_eq!(json["health"]["warning"], 1);
        assert_eq!(json["health"]["error"], 0);
        assert_eq!(json["health"]["score"], 75);
        assert!(json["history"].as_array().expect("历史列表").is_empty());
        assert!(json["historyError"].is_null());
    }

    #[test]
    fn every_scan_appends_one_record_to_the_history() {
        let dir = std::env::temp_dir().join("envpilot-history-payload");
        let _ = std::fs::remove_dir_all(&dir);
        let os = FakeOs::new();

        let first = environment_with(&os, Some(&dir));
        let second = environment_with(&os, Some(&dir));

        assert_eq!(first.history.len(), 1);
        assert_eq!(second.history.len(), 2);
        assert!(second.history_error.is_none());
        // 一个已安装的工具都没有：不给分，也不编一个数字出来。
        assert_eq!(second.health.score, None);
        assert_eq!(second.history[1].score, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_history_file_is_reported_instead_of_failing_the_scan() {
        let dir = std::env::temp_dir().join("envpilot-history-broken");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("history.json"), "{not json").unwrap();
        let os = FakeOs::new();

        let payload = environment_with(&os, Some(&dir));

        assert!(payload.history.is_empty());
        assert!(payload.history_error.unwrap().contains("解析失败"));
        assert_eq!(payload.health.score, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plan_goal_payload_is_camel_case_for_the_frontend() {
        let os = FakeOs::new();
        os.with_path_dirs(["/opt/homebrew/bin"])
            .with_executable("/opt/homebrew/bin/brew")
            .with_temp("/tmp/envpilot-verify");

        let view = plan_with(&os, execute::Action::Install, "git", None, None).unwrap();
        let json = serde_json::to_value(&view).expect("计划必须能序列化");

        assert_eq!(json["goal"]["action"], "install");
        assert_eq!(json["goal"]["tool"], "git");
        assert_eq!(json["steps"][0]["program"], "brew");
        assert_eq!(json["steps"][0]["args"][0], "install");
        assert_eq!(json["steps"][0]["needsConfirmation"], false);
        assert_eq!(json["steps"][0]["scope"], "写入 Homebrew 前缀 /opt/homebrew");
    }
}
