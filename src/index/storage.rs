//! 索引持久化模块：JSON 序列化、反序列化与增量更新。
//!
//! 核心类型 [`IndexStore`] 封装索引的读写操作。

use super::InvertedIndex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 索引文件的持久化格式。
///
/// 额外存储了索引根目录路径和创建时间，方便 `status` 命令展示。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexFile {
    /// 索引根目录
    pub root: PathBuf,
    /// 索引创建/更新时间
    pub updated_at: String,
    /// 倒排索引内容
    pub index: InvertedIndex,
}

/// 索引存储管理器。
pub struct IndexStore {
    /// 索引文件路径（通常为 `<目录>/.rskb_index.json`）
    index_path: PathBuf,
}

impl IndexStore {
    /// 创建新的 IndexStore。
    ///
    /// `index_path` 是 JSON 索引文件的完整路径。
    pub fn new(index_path: PathBuf) -> Self {
        Self { index_path }
    }

    /// 默认索引文件名。
    pub const DEFAULT_INDEX_FILENAME: &'static str = ".rskb_index.json";

    /// 从索引目录构造 IndexStore（使用默认文件名）。
    pub fn for_root(root: &Path) -> Self {
        Self::new(root.join(Self::DEFAULT_INDEX_FILENAME))
    }

    /// 保存索引到 JSON 文件。
    pub fn save(
        &self,
        root: &Path,
        index: &InvertedIndex,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let index_file = IndexFile {
            root: root.to_path_buf(),
            updated_at: chrono_now(),
            index: index.clone(),
        };

        let json = serde_json::to_string_pretty(&index_file)?;
        fs::write(&self.index_path, json)?;
        Ok(())
    }

    /// 从 JSON 文件加载索引。
    pub fn load(&self) -> Result<Option<IndexFile>, Box<dyn std::error::Error>> {
        if !self.index_path.exists() {
            return Ok(None);
        }

        let json = fs::read_to_string(&self.index_path)?;
        let index_file: IndexFile = serde_json::from_str(&json)?;
        Ok(Some(index_file))
    }

    /// 检查索引文件是否存在。
    pub fn exists(&self) -> bool {
        self.index_path.exists()
    }
}

/// 简单的当前时间字符串（不引入 chrono crate）。
fn chrono_now() -> String {
    use std::time::UNIX_EPOCH;
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();

    // 粗略转换为日期时间字符串（UTC+8 北京时间）
    let days_since_epoch = secs / 86400;
    let time_of_day = secs % 86400;
    let hours = time_of_day / 3600 + 8; // UTC+8
    let hours = hours % 24;
    let minutes = (time_of_day % 3600) / 60;
    let seconds = time_of_day % 60;

    // 计算年月日（简化版，从 1970-01-01 起算）
    let (year, month, day) = days_to_ymd(days_since_epoch as i64);

    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, month, day, hours, minutes, seconds
    )
}

/// 将自 Unix epoch 以来的天数转换为 (年, 月, 日)。
fn days_to_ymd(mut days: i64) -> (i64, u32, u32) {
    let mut year = 1970i64;
    loop {
        let days_in_year = if is_leap(year) { 366 } else { 365 };
        if days < days_in_year {
            break;
        }
        days -= days_in_year;
        year += 1;
    }

    let month_days = if is_leap(year) {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };

    let mut month = 1u32;
    for &md in &month_days {
        if days < md as i64 {
            break;
        }
        days -= md as i64;
        month += 1;
    }

    (year, month, (days + 1) as u32)
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// 清理索引中的死文档（文件已被删除的文档）。
pub fn clean_dead_documents(index: &mut InvertedIndex, root: &Path) {
    let dead_ids: Vec<usize> = index
        .documents
        .iter()
        .enumerate()
        .filter_map(|(id, doc)| {
            let abs_path = root.join(&doc.rel_path);
            if abs_path.exists() {
                None
            } else {
                Some(id)
            }
        })
        .collect();

    // 从后往前移除，避免索引偏移
    for &doc_id in dead_ids.iter().rev() {
        for pl in index.postings.values_mut() {
            pl.entries.retain(|e| e.doc_id != doc_id);
            pl.df = pl.entries.len();
        }
        // 对更大 doc_id 的 entry 重新编号
        for pl in index.postings.values_mut() {
            for e in &mut pl.entries {
                if e.doc_id > doc_id {
                    e.doc_id -= 1;
                }
            }
        }
        index.documents.remove(doc_id);
    }

    index.total_docs = index.documents.len();
}

// ---------------------------------------------------------------------------
// 单元测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::DocumentMeta;
    use tempfile::TempDir;

    #[test]
    fn test_save_and_load() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = TempDir::new()?;
        let root = tmp.path();
        let store = IndexStore::for_root(root);

        let mut index = InvertedIndex::new();
        index.documents.push(DocumentMeta {
            rel_path: PathBuf::from("test.md"),
            mtime: SystemTime::now(),
            token_count: 10,
        });

        store.save(root, &index)?;
        assert!(store.exists());

        let loaded = store.load()?;
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().index.documents.len(), 1);

        Ok(())
    }

    #[test]
    fn test_load_nonexistent() -> Result<(), Box<dyn std::error::Error>> {
        let store = IndexStore::new(PathBuf::from("/nonexistent/path/index.json"));
        let result = store.load()?;
        assert!(result.is_none());
        Ok(())
    }
}
