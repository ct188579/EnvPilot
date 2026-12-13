use thiserror::Error;

#[derive(Debug, Error)]
pub enum KnowledgeError {
    #[error("读取 {file} 失败：{source}")]
    Io {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file} 解析失败：{source}")]
    Parse {
        file: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("{file} 不合法：{message}")]
    Invalid { file: String, message: String },
    #[error("manifest id `{0}` 重复")]
    Duplicate(String),
    #[error("{0} 缺失")]
    Missing(&'static str),
}
