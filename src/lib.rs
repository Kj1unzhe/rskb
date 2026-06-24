//! `rskb` — Rust Search Knowledge Base
//!
//! 基于倒排索引 + TF-IDF 的本地知识库全文搜索系统。
//!
//! # 模块
//!
//! - [`tokenizer`] — 分词（Bigram 中文 + 英文空格切分）
//! - [`index`] — 倒排索引构建、TF-IDF 打分、JSON 持久化
//! - [`search`] — 查询解析、检索、排序、高亮

pub mod index;
pub mod search;
pub mod tokenizer;
