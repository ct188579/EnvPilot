//! 扫描历史：每次扫描记一条（时间 + 健康度），写在应用配置目录，重启后还在。
//!
//! 只存时间和评分，不存快照本身；读不出来时如实报错，不覆盖、不编数据。

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// 最多保留的条数，超出后丢掉最旧的。
const LIMIT: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScanRecord {
    /// 扫描时刻，Unix 毫秒。
    pub at: u64,
    /// 当时的环境健康度；一个已安装的工具都没有时为 None。
    pub score: Option<u8>,
}

fn path(dir: &Path) -> PathBuf {
    dir.join("history.json")
}

pub fn load(dir: &Path) -> Result<Vec<ScanRecord>, String> {
    match fs::read_to_string(path(dir)) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|err| format!("history.json 解析失败：{err}"))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(format!("读取 history.json 失败：{err}")),
    }
}

fn save(dir: &Path, records: &[ScanRecord]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("创建配置目录失败：{err}"))?;
    let text = serde_json::to_string_pretty(records).map_err(|err| err.to_string())?;
    let target = path(dir);
    let temp = target.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|err| format!("写 history.json 失败：{err}"))?;
    fs::rename(&temp, &target).map_err(|err| format!("替换 history.json 失败：{err}"))
}

/// 追加一条并裁到最近 [`LIMIT`] 条，返回裁剪后的全部记录。
pub fn append(dir: &Path, record: ScanRecord) -> Result<Vec<ScanRecord>, String> {
    let mut records = load(dir)?;
    records.push(record);
    if records.len() > LIMIT {
        records.drain(..records.len() - LIMIT);
    }
    save(dir, &records)?;
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("envpilot-history-{name}"));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn record(at: u64, score: Option<u8>) -> ScanRecord {
        ScanRecord { at, score }
    }

    #[test]
    fn missing_file_reads_as_empty_and_appends_persist() {
        let dir = temp_dir("roundtrip");
        assert_eq!(load(&dir).unwrap(), Vec::new());

        let records = append(&dir, record(1, Some(80))).unwrap();
        assert_eq!(records, vec![record(1, Some(80))]);
        append(&dir, record(2, None)).unwrap();

        assert_eq!(load(&dir).unwrap(), vec![record(1, Some(80)), record(2, None)]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_most_recent_records_are_kept() {
        let dir = temp_dir("cap");
        for at in 0..(LIMIT as u64 + 5) {
            append(&dir, record(at, Some(50))).unwrap();
        }

        let records = load(&dir).unwrap();
        assert_eq!(records.len(), LIMIT);
        assert_eq!(records[0].at, 5, "最旧的 5 条应该被丢掉");
        assert_eq!(records[LIMIT - 1].at, LIMIT as u64 + 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_reported_and_left_alone() {
        let dir = temp_dir("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(path(&dir), "{not json").unwrap();

        let err = append(&dir, record(1, Some(80))).unwrap_err();
        assert!(err.contains("解析失败"), "{err}");
        assert_eq!(fs::read_to_string(path(&dir)).unwrap(), "{not json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_serialize_camel_case() {
        let json = serde_json::to_value(record(7, Some(100))).unwrap();
        assert_eq!(json["at"], 7);
        assert_eq!(json["score"], 100);
    }
}
