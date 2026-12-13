//! 模型配置：非密钥部分写 `models.json`，API key 只进系统钥匙串。

use std::{
    fs,
    path::{Path, PathBuf},
};

use envpilot_model::{delete_api_key, load_api_key, save_api_key};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredModel {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub base_url: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub base_url: String,
    pub name: String,
    pub has_key: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveModelInput {
    pub label: String,
    pub provider: String,
    pub base_url: String,
    pub name: String,
    /// 缺省表示不动钥匙串；空字符串表示删掉已存的 key。
    #[serde(default)]
    pub api_key: Option<String>,
}

fn path(dir: &Path) -> PathBuf {
    dir.join("models.json")
}

pub fn load(dir: &Path) -> Result<Vec<StoredModel>, String> {
    match fs::read_to_string(path(dir)) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|err| format!("models.json 解析失败：{err}"))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(format!("读取 models.json 失败：{err}")),
    }
}

pub fn save(dir: &Path, models: &[StoredModel]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("创建配置目录失败：{err}"))?;
    let text = serde_json::to_string_pretty(models).map_err(|err| err.to_string())?;
    let target = path(dir);
    let temp = target.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|err| format!("写 models.json 失败：{err}"))?;
    fs::rename(&temp, &target).map_err(|err| format!("替换 models.json 失败：{err}"))
}

pub fn views(dir: &Path) -> Result<Vec<ModelView>, String> {
    load(dir)?
        .into_iter()
        .map(|model| {
            let has_key = load_api_key(&model.id)
                .map_err(|err| err.to_string())?
                .is_some();
            Ok(ModelView {
                id: model.id,
                label: model.label,
                provider: model.provider,
                base_url: model.base_url,
                name: model.name,
                has_key,
            })
        })
        .collect()
}

pub fn add(dir: &Path, input: SaveModelInput) -> Result<ModelView, String> {
    let label = input.label.trim();
    let name = input.name.trim();
    let base_url = input.base_url.trim();
    if label.is_empty() {
        return Err("显示名称不能为空".to_string());
    }
    if name.is_empty() {
        return Err("模型 ID 不能为空".to_string());
    }
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        return Err("Base URL 必须以 http:// 或 https:// 开头".to_string());
    }

    let id = format!(
        "model-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|err| err.to_string())?
            .as_nanos()
    );
    let has_key = match &input.api_key {
        Some(api_key) => {
            save_api_key(&id, api_key).map_err(|err| err.to_string())?;
            !api_key.trim().is_empty()
        }
        None => false,
    };

    let stored = StoredModel {
        id: id.clone(),
        label: label.to_string(),
        provider: input.provider,
        base_url: base_url.to_string(),
        name: name.to_string(),
    };
    let view = ModelView {
        id: stored.id.clone(),
        label: stored.label.clone(),
        provider: stored.provider.clone(),
        base_url: stored.base_url.clone(),
        name: stored.name.clone(),
        has_key,
    };
    let mut models = load(dir)?;
    models.push(stored);
    if let Err(err) = save(dir, &models) {
        let _ = delete_api_key(&id);
        return Err(err);
    }

    Ok(view)
}

pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    let mut models = load(dir)?;
    let before = models.len();
    models.retain(|model| model.id != id);
    if models.len() == before {
        return Err(format!("没有模型 {id}"));
    }
    save(dir, &models)?;
    delete_api_key(id).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("envpilot-models-{name}"));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn model(id: &str) -> StoredModel {
        StoredModel {
            id: id.to_string(),
            label: "本机 Ollama".to_string(),
            provider: "ollama".to_string(),
            base_url: "http://localhost:11434/v1".to_string(),
            name: "qwen2.5".to_string(),
        }
    }

    #[test]
    fn missing_file_reads_as_empty_and_roundtrips() {
        let dir = temp_dir("roundtrip");
        assert_eq!(load(&dir).unwrap(), Vec::new());

        save(&dir, &[model("a"), model("b")]).unwrap();
        assert_eq!(load(&dir).unwrap(), vec![model("a"), model("b")]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_json_is_reported() {
        let dir = temp_dir("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(path(&dir), "{not json").unwrap();
        assert!(load(&dir).unwrap_err().contains("解析失败"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_rejects_empty_names_and_non_http_endpoints() {
        let dir = temp_dir("validate");
        let mut input = SaveModelInput {
            label: "".to_string(),
            provider: "ollama".to_string(),
            base_url: "http://localhost:11434/v1".to_string(),
            name: "qwen".to_string(),
            api_key: None,
        };
        assert!(add(&dir, input.clone()).is_err());

        input.label = "本地".to_string();
        input.name = " ".to_string();
        assert!(add(&dir, input.clone()).is_err());

        input.name = "qwen".to_string();
        input.base_url = "file:///etc/passwd".to_string();
        assert!(add(&dir, input).is_err());
    }

    #[test]
    fn add_without_key_never_touches_the_keychain() {
        let dir = temp_dir("no-key");
        let view = add(
            &dir,
            SaveModelInput {
                label: "本地 Ollama".to_string(),
                provider: "ollama".to_string(),
                base_url: "http://localhost:11434/v1".to_string(),
                name: "qwen2.5".to_string(),
                api_key: None,
            },
        )
        .unwrap();
        assert!(!view.has_key);
        assert_eq!(load(&dir).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn view_serializes_camel_case() {
        let json = serde_json::to_value(ModelView {
            id: "m".to_string(),
            label: "本地".to_string(),
            provider: "ollama".to_string(),
            base_url: "http://localhost:11434/v1".to_string(),
            name: "qwen".to_string(),
            has_key: true,
        })
        .unwrap();
        assert_eq!(json["hasKey"], true);
        assert_eq!(json["baseUrl"], "http://localhost:11434/v1");
    }

    /// 会真的读写系统钥匙串，默认不跑：`cargo test keychain_roundtrip -- --ignored`。
    #[test]
    #[ignore]
    fn keychain_roundtrip_persists_key_and_removes_it() {
        let dir = temp_dir("keychain-roundtrip");
        let view = add(
            &dir,
            SaveModelInput {
                label: "自检".to_string(),
                provider: "deepseek".to_string(),
                base_url: "https://api.deepseek.com/v1".to_string(),
                name: "deepseek-chat".to_string(),
                api_key: Some("envpilot-integration-key".to_string()),
            },
        )
        .unwrap();
        assert!(view.has_key);
        assert!(views(&dir).unwrap()[0].has_key);        assert_eq!(load(&dir).unwrap()[0].name, "deepseek-chat");

        remove(&dir, &view.id).unwrap();
        assert!(views(&dir).unwrap().is_empty());
        assert_eq!(load(&dir).unwrap(), Vec::new());
        let _ = fs::remove_dir_all(&dir);
    }
}
