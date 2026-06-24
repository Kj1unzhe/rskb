//! `rskb` — Rust Search Knowledge Base
//!
//! 基于倒排索引 + TF-IDF 的本地知识库全文搜索 CLI 工具。
//!
//! 用法：
//! ```text
//! rskb index <目录>           扫描目录并建立索引
//! rskb search <关键词...>     全文搜索
//! rskb status                查看索引统计
//! ```

use clap::{Parser, Subcommand};
use rskb::index::{self, BuildOptions, InvertedIndex};
use rskb::search::{self, QueryParser, Searcher};

use owo_colors::OwoColorize;
use std::path::{Path, PathBuf};
use std::time::Instant;

// ---------------------------------------------------------------------------
// CLI 定义
// ---------------------------------------------------------------------------

/// Rust Search Knowledge Base — 本地知识库全文搜索系统
#[derive(Parser)]
#[command(name = "rskb", version = "0.1.0", about = "本地知识库全文搜索系统")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 扫描目录并建立索引
    Index {
        /// 要索引的目录路径
        directory: PathBuf,

        /// 强制全量重建索引（忽略增量更新）
        #[arg(short, long)]
        force: bool,

        /// 工作线程数（默认自动检测）
        #[arg(short, long, default_value = "0")]
        threads: usize,
    },

    /// 全文搜索
    Search {
        /// 搜索关键词（AND 语义，用双引号括起精确短语）
        keywords: Vec<String>,

        /// 返回结果数量上限
        #[arg(short, long, default_value = "10")]
        limit: usize,

        /// 以 JSON 格式输出结果
        #[arg(short, long)]
        json: bool,

        /// 索引文件路径（默认为当前目录的 .rskb_index.json）
        #[arg(short, long)]
        index: Option<PathBuf>,
    },

    /// 查看索引统计信息
    Status {
        /// 索引文件路径（默认当前目录下的 .rskb_index.json）
        #[arg(short, long)]
        index: Option<PathBuf>,
    },
}

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

fn main() {
    let cli = Cli::parse();

    let result = match cli.command {
        Command::Index {
            directory,
            force,
            threads,
        } => cmd_index(&directory, force, threads),
        Command::Search {
            keywords,
            limit,
            json,
            index,
        } => cmd_search(&keywords, limit, json, index.as_deref()),
        Command::Status { index } => cmd_status(index.as_deref()),
    };

    if let Err(e) = result {
        eprintln!("{} {}", "错误:".red().bold(), e);
        std::process::exit(1);
    }
}

// ---------------------------------------------------------------------------
// 子命令实现
// ---------------------------------------------------------------------------

/// 执行 `index` 子命令。
fn cmd_index(root: &Path, force: bool, threads: usize) -> Result<(), Box<dyn std::error::Error>> {
    let root = root.canonicalize()?;

    if !root.is_dir() {
        return Err(format!("'{}' 不是一个有效的目录", root.display()).into());
    }

    // 尝试加载已有索引
    let store = rskb::index::storage::IndexStore::for_root(&root);
    let existing = if force {
        None
    } else {
        store.load()?.map(|f| {
            // 清理已删除的文件
            let mut idx = f.index;
            rskb::index::storage::clean_dead_documents(&mut idx, &root);
            idx
        })
    };

    let options = BuildOptions { force, threads };

    let files = index::collect_files(&root)?;
    let file_count = files.len();

    eprintln!(
        "{} 扫描到 {} 个文件，开始建索引...",
        "→".cyan().bold(),
        file_count
    );

    let start = Instant::now();
    let idx = index::build_index(&root, existing.as_ref(), &options)?;
    let elapsed = start.elapsed();

    // 保存索引
    store.save(&root, &idx)?;

    println!();
    println!(
        "{} 索引构建完成 ({:.1}s)",
        "✓".green().bold(),
        elapsed.as_secs_f64()
    );
    println!("  索引词条: {}", idx.token_count());
    println!("  文件总数: {}", idx.doc_count());
    println!(
        "  索引文件: {}",
        root.join(rskb::index::storage::IndexStore::DEFAULT_INDEX_FILENAME)
            .display()
    );

    Ok(())
}

/// 执行 `search` 子命令。
fn cmd_search(
    keywords: &[String],
    limit: usize,
    json: bool,
    index_path: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    if keywords.is_empty() {
        return Err("请提供搜索关键词".into());
    }

    // 加载索引
    let (idx, root) = load_index(index_path)?;

    // 解析查询
    let query_str = keywords.join(" ");
    let parser = QueryParser::new();
    let query_terms = parser.parse(&query_str);

    if query_terms.is_empty() {
        return Err("无法解析查询".into());
    }

    // 搜索
    let searcher = Searcher::new(idx, Some(root));
    let start = Instant::now();
    let results = searcher.search(&query_terms, limit);
    let elapsed = start.elapsed();

    if json {
        output_json(&results, &query_str, elapsed);
    } else {
        output_human(&results, &query_str, elapsed);
    }

    Ok(())
}

/// 执行 `status` 子命令。
fn cmd_status(index_path: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    let (idx, _root) = load_index(index_path)?;

    println!("{}", "索引统计".bold().underline());
    println!("  文档总数: {}", idx.doc_count());
    println!("  唯一词条: {}", idx.token_count());
    println!();

    // 显示前 10 个被索引的文件
    if !idx.documents.is_empty() {
        println!("{}", "已索引文件 (前 10 个):".bold());
        for doc in idx.documents.iter().take(10) {
            println!("  - {}", doc.rel_path.display());
        }
        if idx.documents.len() > 10 {
            println!("  ... 还有 {} 个文件", idx.documents.len() - 10);
        }
    } else {
        println!("  还没有索引任何文件。请先运行 `rskb index <目录>`");
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// 辅助函数
// ---------------------------------------------------------------------------

/// 加载索引文件。返回 (索引, 根目录)。
fn load_index(
    index_path: Option<&Path>,
) -> Result<(InvertedIndex, PathBuf), Box<dyn std::error::Error>> {
    let store = if let Some(path) = index_path {
        rskb::index::storage::IndexStore::new(path.to_path_buf())
    } else {
        let cwd = std::env::current_dir()?;
        rskb::index::storage::IndexStore::for_root(&cwd)
    };

    if !store.exists() {
        return Err("未找到索引文件。请先运行 `rskb index <目录>` 建立索引。\
             \n提示：如果索引文件在其他目录，请使用 `--index` 参数指定路径。"
            .into());
    }

    let index_file = store.load()?.ok_or("无法加载索引文件，文件可能已损坏")?;

    Ok((index_file.index, index_file.root))
}

/// 人类可读格式输出搜索结果。
fn output_human(results: &[search::SearchResult], query: &str, elapsed: std::time::Duration) {
    println!();

    if results.is_empty() {
        println!(
            "{} \"{}\" — {}",
            "🔍 搜索".bold(),
            query.yellow(),
            "未找到结果".dimmed()
        );
        return;
    }

    println!(
        "{} \"{}\" — 找到 {} 个结果 ({:.2}s)",
        "🔍 搜索".bold(),
        query.yellow(),
        results.len().to_string().green().bold(),
        elapsed.as_secs_f64(),
    );

    // 归一化得分到 0-100
    let max_score = results.first().map(|r| r.score).unwrap_or(1.0).max(1.0);

    for (i, result) in results.iter().enumerate() {
        let normalized = (result.score / max_score * 100.0).min(100.0);
        println!();
        println!(
            "{}. 📄 {} ({})",
            (i + 1).to_string().bold(),
            result.path.display().cyan(),
            format!("得分: {:.1}", normalized).dimmed(),
        );

        // 显示高亮片段
        let highlighted = search::highlight_snippets(&result.snippets, &result.matched_terms);
        for snippet in &highlighted {
            println!("   ...{}...", snippet);
        }
    }

    println!();
}

/// JSON 格式输出搜索结果。
fn output_json(results: &[search::SearchResult], query: &str, elapsed: std::time::Duration) {
    let output = serde_json::json!({
        "query": query,
        "elapsed_ms": elapsed.as_millis(),
        "total_results": results.len(),
        "results": results.iter().map(|r| {
            serde_json::json!({
                "path": r.path.display().to_string(),
                "score": r.score,
                "snippets": r.snippets.iter().map(|s| &s.text).collect::<Vec<_>>(),
                "matched_terms": &r.matched_terms,
            })
        }).collect::<Vec<_>>(),
    });

    println!("{}", serde_json::to_string_pretty(&output).unwrap());
}
