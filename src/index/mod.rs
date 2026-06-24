//! 索引模块：倒排索引数据结构与构建。
//!
//! 核心类型：
//! - [`InvertedIndex`] — 从 Token 到 PostingList 的映射
//! - [`PostingList`] — 某个 Token 对应的文档列表
//! - [`PostingEntry`] — 单个文档中的词频与位置信息
//! - [`DocumentMeta`] — 文档元信息
//!
//! 提供并发索引构建与 TF-IDF 打分功能。

pub mod storage;

use crate::tokenizer::{MixedTokenizer, Tokenizer};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::SystemTime;

// ---------------------------------------------------------------------------
// 数据模型
// ---------------------------------------------------------------------------

/// 文档元信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentMeta {
    /// 文档相对于索引根目录的路径
    pub rel_path: PathBuf,
    /// 文件最后修改时间（用于增量更新）
    pub mtime: SystemTime,
    /// 分词后的 Token 总数
    pub token_count: usize,
}

/// 单个文档在某个 Token 下的出现记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostingEntry {
    /// 对应 `InvertedIndex.documents` 的索引
    pub doc_id: usize,
    /// 该 Token 在此文档中出现的次数（Term Frequency）
    pub tf: usize,
    /// 该 Token 在文档中出现的所有位置（用于短语查询）
    pub positions: Vec<usize>,
}

/// 某个 Token 对应的倒排列表。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostingList {
    pub entries: Vec<PostingEntry>,
    /// 文档频率：包含此 Token 的文档数
    pub df: usize,
}

/// 倒排索引。
///
/// `postings` 将每个 Token 映射到它的倒排列表。
/// `documents` 存储所有被索引的文档元信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvertedIndex {
    pub postings: HashMap<String, PostingList>,
    pub documents: Vec<DocumentMeta>,
    /// 索引中的文档总数
    pub total_docs: usize,
}

impl InvertedIndex {
    /// 创建一个空的倒排索引。
    pub fn new() -> Self {
        Self {
            postings: HashMap::new(),
            documents: Vec::new(),
            total_docs: 0,
        }
    }

    /// 返回索引中的唯一 Token 总数。
    pub fn token_count(&self) -> usize {
        self.postings.len()
    }

    /// 返回索引中的文档总数。
    pub fn doc_count(&self) -> usize {
        self.documents.len()
    }

    /// 获取某个 Token 的倒排列表（只读）。
    pub fn get_postings(&self, token: &str) -> Option<&PostingList> {
        self.postings.get(token)
    }
}

impl Default for InvertedIndex {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// TF-IDF 打分
// ---------------------------------------------------------------------------

/// 计算某个 Token 对某个文档的 TF-IDF 得分。
///
/// TF = term_frequency / total_terms_in_doc
/// IDF = log(total_docs / doc_frequency)
/// TF-IDF = TF * IDF
pub fn tfidf_score(tf: usize, doc_token_count: usize, df: usize, total_docs: usize) -> f64 {
    if total_docs == 0 || df == 0 || doc_token_count == 0 {
        return 0.0;
    }

    let tf = tf as f64 / doc_token_count as f64;
    let idf = (total_docs as f64 / df as f64).ln() + 1.0; // +1 平滑，避免 IDF 为 0
    tf * idf
}

/// 对一组查询 Token 在某个文档中的累计 TF-IDF 得分。
pub fn score_document(index: &InvertedIndex, doc_id: usize, query_tokens: &[String]) -> f64 {
    let doc = &index.documents[doc_id];
    let total_docs = index.total_docs;

    query_tokens
        .iter()
        .filter_map(|token| index.postings.get(token))
        .filter_map(|pl| {
            pl.entries
                .iter()
                .find(|e| e.doc_id == doc_id)
                .map(|e| tfidf_score(e.tf, doc.token_count, pl.df, total_docs))
        })
        .sum()
}

// ---------------------------------------------------------------------------
// 并发索引构建
// ---------------------------------------------------------------------------

/// 索引构建选项。
#[derive(Default)]
pub struct BuildOptions {
    /// 是否强制全量重建（忽略 mtime）
    pub force: bool,
    /// 工作线程数（0 = 自动检测）
    pub threads: usize,
}


impl BuildOptions {
    /// 实际使用的线程数。
    pub fn thread_count(&self) -> usize {
        if self.threads > 0 {
            self.threads
        } else {
            thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
        }
    }
}

/// 支持的文件扩展名。
const SUPPORTED_EXTENSIONS: &[&str] = &["md", "txt", "markdown"];

/// 判断是否为支持的文件类型。
fn is_supported_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
        .unwrap_or(false)
}

/// 递归收集目录下所有支持的文件。
pub fn collect_files(root: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_files_recursive(root, root, &mut files)?;
    Ok(files)
}

fn collect_files_recursive(
    _root: &Path,
    current: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), std::io::Error> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            // 跳过隐藏目录
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with('.') {
                    continue;
                }
            }
            collect_files_recursive(_root, &path, files)?;
        } else if is_supported_file(&path) {
            files.push(path);
        }
    }
    Ok(())
}

/// 读取文件内容。
fn read_file(path: &Path) -> Result<String, std::io::Error> {
    fs::read_to_string(path)
}

/// 使用多线程并发构建倒排索引。
///
/// 采用共享工作队列模式：
/// - 文件列表放入 `Arc<Mutex<Vec<PathBuf>>>` 工作队列
/// - 多个 worker 线程竞争弹出文件、读取、分词
/// - 分词结果通过 `mpsc::channel` 发送回主线程
/// - 主线程合并结果到倒排索引
pub fn build_index(
    root: &Path,
    existing_index: Option<&InvertedIndex>,
    options: &BuildOptions,
) -> Result<InvertedIndex, Box<dyn std::error::Error>> {
    let files = collect_files(root)?;

    if files.is_empty() {
        return Ok(InvertedIndex::new());
    }

    // 确定哪些文件需要重新索引
    let files_to_index = match (options.force, existing_index) {
        (true, _) | (false, None) => files,
        (false, Some(idx)) => filter_changed_files(&files, idx, root)?,
    };

    if files_to_index.is_empty() {
        // 没有文件变化，直接返回现有索引
        return Ok(existing_index.cloned().unwrap_or_else(InvertedIndex::new));
    }

    let index = Arc::new(Mutex::new(
        existing_index
            .filter(|_| !options.force)
            .cloned()
            .unwrap_or_else(InvertedIndex::new),
    ));

    let thread_count = options.thread_count().min(files_to_index.len().max(1));

    // 结果 channel：worker → 主线程
    let (tx_results, rx_results) =
        mpsc::channel::<(PathBuf, Vec<Cow<'static, str>>, usize, SystemTime)>();

    // 共享工作队列
    let work_queue = Arc::new(Mutex::new(files_to_index));

    // 启动 worker 线程
    let mut workers = Vec::new();
    for _ in 0..thread_count {
        let queue = Arc::clone(&work_queue);
        let tx = tx_results.clone();
        workers.push(thread::spawn(move || loop {
            let path = {
                let mut q = queue.lock().unwrap();
                q.pop()
            };
            match path {
                None => break,
                Some(path) => {
                    if let Ok(content) = read_file(&path) {
                        let tokenizer = MixedTokenizer::new();
                        let tokens = tokenizer.tokenize(&content);
                        let token_count = tokens.len();
                        let mtime = fs::metadata(&path)
                            .and_then(|m| m.modified())
                            .unwrap_or(SystemTime::UNIX_EPOCH);

                        let owned_tokens: Vec<Cow<'static, str>> = tokens
                            .into_iter()
                            .map(|t| Cow::Owned(t.into_owned()))
                            .collect();

                        let _ = tx.send((path, owned_tokens, token_count, mtime));
                    }
                }
            }
        }));
    }

    // 收集 worker 结果并合并到索引
    drop(tx_results); // 通知 rx_results 不会再有新数据

    for (file_path, tokens, total_tokens, mtime) in rx_results {
        // 计算相对路径
        let rel_path = file_path
            .strip_prefix(root)
            .unwrap_or(&file_path)
            .to_path_buf();

        let mut idx = index.lock().unwrap();

        // 移除旧索引（如果存在）
        idx.remove_document_by_path(&rel_path);

        // 在移除旧文档之后取 doc_id，确保不越界
        let doc_id = idx.documents.len();

        // 按位置记录每个 Token 的出现
        let mut token_positions: HashMap<String, Vec<usize>> = HashMap::new();
        for (pos, token) in tokens.iter().enumerate() {
            token_positions
                .entry(token.to_string())
                .or_default()
                .push(pos);
        }

        // 更新倒排索引
        for (token, positions) in &token_positions {
            let tf = positions.len();
            let entry = idx.postings.entry(token.clone()).or_insert(PostingList {
                entries: Vec::new(),
                df: 0,
            });
            entry.entries.push(PostingEntry {
                doc_id,
                tf,
                positions: positions.clone(),
            });
            entry.df = entry.entries.len();
        }

        idx.documents.push(DocumentMeta {
            rel_path,
            mtime,
            token_count: total_tokens,
        });
        idx.total_docs = idx.documents.len();
    }

    // 等待所有 worker 线程结束
    for worker in workers {
        let _ = worker.join();
    }

    let result = match Arc::try_unwrap(index) {
        Ok(mutex) => mutex.into_inner().unwrap(),
        Err(arc) => (*arc.lock().unwrap()).clone(),
    };

    Ok(result)
}

impl InvertedIndex {
    /// 移除指定路径的文档（用于增量更新时替换）。
    fn remove_document_by_path(&mut self, rel_path: &Path) {
        // 找到该路径对应的 doc_id
        let doc_id = self.documents.iter().position(|d| d.rel_path == rel_path);

        if let Some(doc_id) = doc_id {
            // 从所有 PostingList 中移除该文档的 entry
            for pl in self.postings.values_mut() {
                pl.entries.retain(|e| e.doc_id != doc_id);
                pl.df = pl.entries.len();
            }
            // 移除文档元信息
            self.documents.remove(doc_id);
            self.total_docs = self.documents.len();

            // 对 doc_id 更大的 entry 进行重新编号
            for pl in self.postings.values_mut() {
                for e in &mut pl.entries {
                    if e.doc_id > doc_id {
                        e.doc_id -= 1;
                    }
                }
            }
        }
    }
}

/// 根据 mtime 过滤出需要重新索引的文件。
fn filter_changed_files(
    files: &[PathBuf],
    existing: &InvertedIndex,
    root: &Path,
) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    // 构建已有索引的路径→mtime 映射
    let existing_map: HashMap<&Path, SystemTime> = existing
        .documents
        .iter()
        .map(|d| (d.rel_path.as_path(), d.mtime))
        .collect();

    let mut changed = Vec::new();

    for file in files {
        let current_mtime = fs::metadata(file)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);

        // 用根目录正确计算相对路径
        let rel = file.strip_prefix(root).unwrap_or(file);

        match existing_map.get(rel) {
            Some(&saved_mtime) if saved_mtime >= current_mtime => {
                // 文件未变化，跳过
            }
            _ => {
                // 新文件或已修改
                changed.push(file.clone());
            }
        }
    }

    // 检测已删除的文件（在索引中但不在磁盘上）
    // 这个逻辑在 build_index 调用方处理

    Ok(changed)
}

// ---------------------------------------------------------------------------
// 单元测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tfidf_empty() {
        assert_eq!(tfidf_score(5, 0, 3, 10), 0.0);
    }

    #[test]
    fn test_tfidf_basic() {
        // 10 个文档，3 个包含此词，该文档 100 个词中出现 5 次
        let score = tfidf_score(5, 100, 3, 10);
        assert!(score > 0.0);
    }

    #[test]
    fn test_tfidf_rare_term_scores_higher() {
        // 稀有词（df=1）vs 常见词（df=50），其他条件相同
        let rare = tfidf_score(3, 100, 1, 100);
        let common = tfidf_score(3, 100, 50, 100);
        assert!(rare > common);
    }

    #[test]
    fn test_inverted_index_new() {
        let idx = InvertedIndex::new();
        assert_eq!(idx.doc_count(), 0);
        assert_eq!(idx.token_count(), 0);
    }

    #[test]
    fn test_is_supported_file() {
        assert!(is_supported_file(Path::new("test.md")));
        assert!(is_supported_file(Path::new("test.txt")));
        assert!(is_supported_file(Path::new("test.markdown")));
        assert!(!is_supported_file(Path::new("test.pdf")));
        assert!(!is_supported_file(Path::new("test.rs")));
    }
}
