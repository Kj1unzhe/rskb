//! 搜索模块：查询解析、检索、排序、高亮与片段提取。
//!
//! 核心类型：
//! - [`QueryTerm`] — 单个查询词或精确短语
//! - [`SearchResult`] — 搜索结果
//! - [`Searcher`] — 搜索执行器

use crate::index::{self, InvertedIndex, PostingEntry};
use crate::tokenizer::{MixedTokenizer, Tokenizer};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// 查询表示
// ---------------------------------------------------------------------------

/// 查询词。
#[derive(Debug, Clone, PartialEq)]
pub enum QueryTerm {
    /// 单个 Token
    Single(String),
    /// 精确短语（Token 必须连续相邻出现）
    Phrase(Vec<String>),
}

/// 搜索结果。
#[derive(Debug, Clone)]
pub struct SearchResult {
    /// 文档 ID（对应 InvertedIndex.documents 索引）
    pub doc_id: usize,
    /// 文档路径
    pub path: PathBuf,
    /// TF-IDF 得分
    pub score: f64,
    /// 上下文片段列表
    pub snippets: Vec<Snippet>,
    /// 匹配到的查询词（用于高亮）
    pub matched_terms: Vec<String>,
}

/// 搜索结果中的一个高亮片段。
#[derive(Debug, Clone)]
pub struct Snippet {
    /// 片段文本（未高亮标记）
    pub text: String,
    /// 片段在文档中的起始字符偏移
    pub start: usize,
}

// ---------------------------------------------------------------------------
// 查询解析
// ---------------------------------------------------------------------------

/// 查询解析器。
///
/// 解析用户输入的搜索字符串：
/// - 默认按空格分割为单个 Token（AND 语义）
/// - 双引号内的内容作为精确短语
///
/// # Examples
///
/// ```
/// use rskb::search::QueryParser;
///
/// let parser = QueryParser::new();
/// let terms = parser.parse("Rust \"所有权系统\" 并发");
/// assert_eq!(terms.len(), 3); // Single("rust"), Phrase(["所有","有权","权系","系统"]), Single("并发")
/// ```
pub struct QueryParser {
    tokenizer: MixedTokenizer,
}

impl QueryParser {
    pub fn new() -> Self {
        Self {
            tokenizer: MixedTokenizer::new(),
        }
    }

    /// 解析查询字符串，返回查询词列表。
    pub fn parse(&self, query: &str) -> Vec<QueryTerm> {
        let mut terms = Vec::new();
        let chars: Vec<char> = query.chars().collect();
        let mut i = 0;

        while i < chars.len() {
            // 跳过空白
            if chars[i].is_whitespace() {
                i += 1;
                continue;
            }

            // 双引号括起的精确短语
            if chars[i] == '"' {
                i += 1; // 跳过开始的引号
                let mut phrase = String::new();
                while i < chars.len() && chars[i] != '"' {
                    phrase.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    i += 1; // 跳过结束的引号
                }

                if !phrase.is_empty() {
                    // 对短语内容分词
                    let tokens: Vec<String> = self
                        .tokenizer
                        .tokenize(&phrase)
                        .into_iter()
                        .map(|t| t.to_lowercase())
                        .collect();
                    if !tokens.is_empty() {
                        terms.push(QueryTerm::Phrase(tokens));
                    }
                }
            } else {
                // 普通 Token
                let start = i;
                while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '"' {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                if !word.is_empty() {
                    // 对非引号内容也做分词（处理中文连续输入）
                    let sub_tokens: Vec<String> = self
                        .tokenizer
                        .tokenize(&word)
                        .into_iter()
                        .map(|t| t.to_lowercase())
                        .collect();
                    if sub_tokens.is_empty() {
                        // 分词器没有产出（纯英文单词），保留原词
                        terms.push(QueryTerm::Single(word.to_lowercase()));
                    } else {
                        for t in sub_tokens {
                            terms.push(QueryTerm::Single(t));
                        }
                    }
                }
            }
        }

        terms
    }
}

impl Default for QueryParser {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// 搜索执行
// ---------------------------------------------------------------------------

/// 搜索执行器。
pub struct Searcher {
    index: InvertedIndex,
    /// 文档根目录，用于读取文件提取片段
    root: Option<PathBuf>,
}

impl Searcher {
    /// 创建搜索执行器。
    ///
    /// `root` 是索引构建时的根目录，用于解析文档相对路径读取原文。
    pub fn new(index: InvertedIndex, root: Option<PathBuf>) -> Self {
        Self { index, root }
    }

    /// 执行搜索，返回按得分降序排列的结果。
    pub fn search(&self, query_terms: &[QueryTerm], limit: usize) -> Vec<SearchResult> {
        if self.index.documents.is_empty() || query_terms.is_empty() {
            return Vec::new();
        }

        // Step 1: 收集候选文档集合（AND 语义取交集）
        let candidate_docs = self.collect_candidates(query_terms);
        if candidate_docs.is_empty() {
            return Vec::new();
        }

        // Step 2: 对每个候选文档计算得分
        let mut scored: Vec<(usize, f64)> = candidate_docs
            .into_iter()
            .map(|doc_id| {
                let score = self.score_query(doc_id, query_terms);
                (doc_id, score)
            })
            .filter(|(_, score)| *score > 0.0)
            .collect();

        // Step 3: 按得分降序排列
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        // Step 4: 截取前 N 个，生成 SearchResult
        scored
            .into_iter()
            .take(limit)
            .filter_map(|(doc_id, score)| self.build_result(doc_id, score, query_terms))
            .collect()
    }

    /// 收集候选文档（AND 语义：文档必须包含所有查询词/短语）。
    fn collect_candidates(&self, query_terms: &[QueryTerm]) -> Vec<usize> {
        let mut doc_sets: Vec<Vec<usize>> = Vec::new();

        for term in query_terms {
            match term {
                QueryTerm::Single(token) => {
                    if let Some(pl) = self.index.get_postings(token) {
                        doc_sets.push(pl.entries.iter().map(|e| e.doc_id).collect());
                    } else {
                        // 有任何查询词不存在 → AND 语义下结果为空
                        return Vec::new();
                    }
                }
                QueryTerm::Phrase(tokens) => {
                    let phrase_docs = self.find_phrase_docs(tokens);
                    if phrase_docs.is_empty() {
                        return Vec::new();
                    }
                    doc_sets.push(phrase_docs);
                }
            }
        }

        // 取所有集合的交集
        if doc_sets.is_empty() {
            return Vec::new();
        }

        let mut intersection = doc_sets[0].clone();
        for doc_set in &doc_sets[1..] {
            intersection.retain(|id| doc_set.contains(id));
        }

        intersection
    }

    /// 查找包含精确短语的文档 ID 列表。
    fn find_phrase_docs(&self, tokens: &[String]) -> Vec<usize> {
        if tokens.is_empty() {
            return Vec::new();
        }

        // 获取每个 token 的 posting list
        let postings: Vec<Vec<&PostingEntry>> = tokens
            .iter()
            .filter_map(|t| self.index.get_postings(t))
            .map(|pl| pl.entries.iter().collect())
            .collect();

        if postings.len() != tokens.len() {
            return Vec::new(); // 有 token 不存在
        }

        // 取所有 posting list 中文档的交集
        let mut doc_ids: Vec<usize> = postings[0].iter().map(|e| e.doc_id).collect();
        for pl in &postings[1..] {
            let ids: Vec<usize> = pl.iter().map(|e| e.doc_id).collect();
            doc_ids.retain(|id| ids.contains(id));
        }

        // 在交集中的文档里验证位置连续性
        doc_ids.retain(|doc_id| {
            // 对每个 token 找到它在该文档中的位置列表
            let positions_per_token: Vec<&Vec<usize>> = postings
                .iter()
                .filter_map(|entries| {
                    entries
                        .iter()
                        .find(|e| e.doc_id == *doc_id)
                        .map(|e| &e.positions)
                })
                .collect();

            if positions_per_token.len() != tokens.len() {
                return false;
            }

            // 检查是否存在连续位置序列
            // 对于第一个 token 的每个位置，检查后续 token 是否依次相邻
            for &first_pos in positions_per_token[0] {
                let mut ok = true;
                for (idx, positions) in positions_per_token.iter().enumerate().skip(1) {
                    let expected = first_pos + idx;
                    if !positions.contains(&expected) {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    return true;
                }
            }
            false
        });

        doc_ids
    }

    /// 计算查询对某个文档的累计得分。
    fn score_query(&self, doc_id: usize, query_terms: &[QueryTerm]) -> f64 {
        let total_docs = self.index.total_docs;
        let doc = &self.index.documents[doc_id];

        let mut total_score = 0.0;

        for term in query_terms {
            match term {
                QueryTerm::Single(token) => {
                    if let Some(pl) = self.index.get_postings(token) {
                        if let Some(entry) = pl.entries.iter().find(|e| e.doc_id == doc_id) {
                            total_score +=
                                index::tfidf_score(entry.tf, doc.token_count, pl.df, total_docs);
                        }
                    }
                }
                QueryTerm::Phrase(tokens) => {
                    // 短语得分：取短语中每个 token 的 TF-IDF 平均值
                    let phrase_score: f64 = tokens
                        .iter()
                        .filter_map(|t| self.index.get_postings(t))
                        .filter_map(|pl| {
                            pl.entries.iter().find(|e| e.doc_id == doc_id).map(|e| {
                                index::tfidf_score(e.tf, doc.token_count, pl.df, total_docs)
                            })
                        })
                        .sum::<f64>()
                        / tokens.len().max(1) as f64;
                    total_score += phrase_score;
                }
            }
        }

        total_score
    }

    /// 为单个文档构建 SearchResult。
    fn build_result(
        &self,
        doc_id: usize,
        score: f64,
        query_terms: &[QueryTerm],
    ) -> Option<SearchResult> {
        let doc = &self.index.documents[doc_id];
        let path = doc.rel_path.clone();

        // 收集匹配的词
        let matched_terms: Vec<String> = query_terms
            .iter()
            .flat_map(|t| match t {
                QueryTerm::Single(s) => vec![s.clone()],
                QueryTerm::Phrase(v) => v.clone(),
            })
            .collect();

        // 提取片段（需要读取文件内容）
        let snippets = self.extract_snippets(doc_id, query_terms);

        Some(SearchResult {
            doc_id,
            path,
            score,
            snippets,
            matched_terms,
        })
    }

    /// 从文档中提取包含匹配词的上下文片段。
    fn extract_snippets(&self, doc_id: usize, query_terms: &[QueryTerm]) -> Vec<Snippet> {
        // 收集所有查询词的文本
        let match_terms: Vec<String> = query_terms
            .iter()
            .flat_map(|t| match t {
                QueryTerm::Single(s) => vec![s.clone()],
                QueryTerm::Phrase(v) => v.clone(),
            })
            .collect();

        // 从文档中读取原始文本
        let doc = &self.index.documents[doc_id];
        let abs_path = if let Some(ref root) = self.root {
            root.join(&doc.rel_path)
        } else {
            doc.rel_path.clone()
        };
        let content = std::fs::read_to_string(&abs_path).unwrap_or_default();

        if content.is_empty() {
            return Vec::new();
        }

        let lower_content = content.to_lowercase();
        let snippet_window = 60; // 上下文窗口（字符数）

        // 在原文中搜索每个匹配词的字符位置
        let mut char_positions: Vec<usize> = Vec::new();
        for term in &match_terms {
            let lower_term = term.to_lowercase();
            let mut search_start = 0;
            while let Some(pos) = lower_content[search_start..].find(&lower_term) {
                let abs_pos = search_start + pos;
                char_positions.push(abs_pos);
                search_start = abs_pos + lower_term.len().max(1);
            }
        }

        if char_positions.is_empty() {
            return Vec::new();
        }

        char_positions.sort();
        char_positions.dedup();

        let content_chars: Vec<char> = content.chars().collect();
        let total_chars = content_chars.len();

        let mut snippets = Vec::new();
        let mut last_end = 0usize;

        for &byte_offset in &char_positions {
            // 将字节偏移转为字符偏移
            let char_offset = content[..byte_offset].chars().count();

            let snippet_start = char_offset.saturating_sub(snippet_window);
            if snippet_start < last_end {
                continue;
            }

            let end = (char_offset + snippet_window).min(total_chars);

            if snippet_start >= end {
                continue;
            }

            let text: String = content_chars[snippet_start..end].iter().collect();
            snippets.push(Snippet {
                text,
                start: snippet_start,
            });

            last_end = end;
        }

        // 最多返回 3 个片段
        snippets.truncate(3);
        snippets
    }
}

// ---------------------------------------------------------------------------
// 高亮
// ---------------------------------------------------------------------------

/// 对文本中的匹配词进行 ANSI 高亮包装。
///
/// 使用 ANSI 转义码将匹配词包裹为 **粗体+下划线**。
/// 如果未传入 `matches`，返回原文本。
pub fn highlight_text(text: &str, matches: &[String]) -> String {
    if matches.is_empty() {
        return text.to_string();
    }

    // 简单实现：逐个匹配词替换
    let mut result = text.to_string();
    for m in matches {
        // 大小写不敏感替换
        let lower = result.to_lowercase();
        if let Some(pos) = lower.find(&m.to_lowercase()) {
            let end = pos + m.len();
            let original = &result[pos..end].to_string();
            let highlighted = format!("\x1b[1;4;33m{}\x1b[0m", original); // 粗体+下划线+黄色
            result.replace_range(pos..end, &highlighted);
        }
    }

    result
}

/// 对片段列表进行高亮处理。
pub fn highlight_snippets(snippets: &[Snippet], matches: &[String]) -> Vec<String> {
    snippets
        .iter()
        .map(|s| highlight_text(&s.text, matches))
        .collect()
}

// ---------------------------------------------------------------------------
// 单元测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_query_parser_single_terms() {
        let parser = QueryParser::new();
        let terms = parser.parse("rust ownership");
        assert_eq!(terms.len(), 2);
        assert_eq!(terms[0], QueryTerm::Single("rust".into()));
        assert_eq!(terms[1], QueryTerm::Single("ownership".into()));
    }

    #[test]
    fn test_query_parser_phrase() {
        let parser = QueryParser::new();
        let terms = parser.parse("\"所有权系统\"");
        assert_eq!(terms.len(), 1);
        match &terms[0] {
            QueryTerm::Phrase(tokens) => {
                // "所有权系统" 分词后应为 ["所有","有权","权系","系统"]
                assert!(tokens.contains(&"所有".to_string()));
                assert!(tokens.contains(&"系统".to_string()));
            }
            _ => panic!("Expected Phrase"),
        }
    }

    #[test]
    fn test_query_parser_mixed() {
        let parser = QueryParser::new();
        let terms = parser.parse("Rust \"所有权系统\" 并发");
        assert_eq!(terms.len(), 3);
        assert_eq!(terms[0], QueryTerm::Single("rust".into()));
        assert!(matches!(&terms[1], QueryTerm::Phrase(_)));
        assert_eq!(terms[2], QueryTerm::Single("并发".into()));
    }

    #[test]
    fn test_query_parser_empty() {
        let parser = QueryParser::new();
        let terms = parser.parse("");
        assert!(terms.is_empty());
    }

    #[test]
    fn test_query_parser_case_insensitive() {
        let parser = QueryParser::new();
        let terms = parser.parse("RUST");
        assert_eq!(terms[0], QueryTerm::Single("rust".into()));
    }

    #[test]
    fn test_highlight_basic() {
        let result = highlight_text("Hello world", &["world".into()]);
        assert!(result.contains("\x1b[")); // 包含 ANSI 转义码
        assert!(result.contains("world"));
        assert!(result.contains("Hello"));
    }

    #[test]
    fn test_highlight_no_match() {
        let result = highlight_text("Hello world", &[]);
        assert_eq!(result, "Hello world");
    }
}
