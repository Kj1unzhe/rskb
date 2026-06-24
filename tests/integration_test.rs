//! 集成测试：端到端测试索引构建和搜索功能。
//!
//! 测试使用 `test_fixtures/` 目录下的示例文件。

use rskb::index::{self, BuildOptions};
use rskb::search::{QueryParser, Searcher};
use rskb::tokenizer::{MixedTokenizer, Tokenizer};
use std::path::PathBuf;

/// 获取 test_fixtures 目录的绝对路径。
fn fixtures_dir() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("test_fixtures");
    path
}

// ---------------------------------------------------------------------------
// 分词集成测试
// ---------------------------------------------------------------------------

#[test]
fn test_tokenize_real_file() {
    let file = fixtures_dir().join("rust-basics.md");
    let content = std::fs::read_to_string(&file).expect("读取测试文件失败");

    let tokenizer = MixedTokenizer::new();
    let tokens = tokenizer.tokenize(&content);

    // 应该产生包含 "所有权" Bigram 的 token
    let has_suoyouquan = tokens.iter().any(|t| t.as_ref() == "所有");
    let has_youquan = tokens.iter().any(|t| t.as_ref() == "有权");
    assert!(has_suoyouquan, "应该包含 '所有' token");
    assert!(has_youquan, "应该包含 '有权' token");

    // 英文 token
    let has_rust = tokens.iter().any(|t| t.as_ref() == "rust");
    assert!(has_rust, "应该包含 'rust' token");
}

// ---------------------------------------------------------------------------
// 索引构建与搜索集成测试
// ---------------------------------------------------------------------------

#[test]
fn test_build_index_and_search() {
    let root = fixtures_dir();

    let options = BuildOptions {
        force: true,
        threads: 1,
    };

    let index = index::build_index(&root, None, &options).expect("索引构建失败");

    // 应该索引了 3 个文件
    assert_eq!(index.doc_count(), 3, "应该有 3 个文档被索引");
    assert!(index.token_count() > 0, "应该有 token 被索引");

    // 搜索测试
    let searcher = Searcher::new(index, Some(fixtures_dir()));
    let parser = QueryParser::new();

    // 搜索 "所有权"
    let terms = parser.parse("所有权");
    let results = searcher.search(&terms, 10);
    assert!(!results.is_empty(), "搜索 '所有权' 应该有结果");

    // 第一个结果得分最高，应该包含 rust-basics.md（内容最多关于所有权）
    let top = &results[0];
    assert!(
        top.path.to_string_lossy().contains("rust-basics")
            || top.path.to_string_lossy().contains("notes"),
        "最相关文档应该是 rust-basics.md 或 notes.txt"
    );
}

// ---------------------------------------------------------------------------
// 短语搜索集成测试
// ---------------------------------------------------------------------------

#[test]
fn test_phrase_search() {
    let root = fixtures_dir();

    let options = BuildOptions {
        force: true,
        threads: 1,
    };

    let index = index::build_index(&root, None, &options).expect("索引构建失败");

    let searcher = Searcher::new(index, Some(fixtures_dir()));
    let parser = QueryParser::new();

    // 精确短语搜索 "所有权规则"
    let terms = parser.parse("\"所有权规则\"");
    let results = searcher.search(&terms, 10);

    // rust-basics.md 包含 "所有权规则："
    assert!(!results.is_empty(), "短语搜索 '所有权规则' 应该有结果");

    // 搜索一个不存在的短语
    let terms = parser.parse("\"不存在的短语xyz\"");
    let results = searcher.search(&terms, 10);
    assert!(results.is_empty(), "不存在的短语应该返回空结果");
}

// ---------------------------------------------------------------------------
// 英文搜索测试
// ---------------------------------------------------------------------------

#[test]
fn test_english_search() {
    let root = fixtures_dir();

    let options = BuildOptions {
        force: true,
        threads: 1,
    };

    let index = index::build_index(&root, None, &options).expect("索引构建失败");

    let searcher = Searcher::new(index, Some(fixtures_dir()));
    let parser = QueryParser::new();

    let terms = parser.parse("send sync trait");
    let results = searcher.search(&terms, 10);

    assert!(!results.is_empty(), "搜索 'send sync trait' 应该有结果");
}

// ---------------------------------------------------------------------------
// 混合中英文搜索
// ---------------------------------------------------------------------------

#[test]
fn test_mixed_language_search() {
    let root = fixtures_dir();

    let options = BuildOptions {
        force: true,
        threads: 1,
    };

    let index = index::build_index(&root, None, &options).expect("索引构建失败");

    let searcher = Searcher::new(index, Some(fixtures_dir()));
    let parser = QueryParser::new();

    let terms = parser.parse("Rust 并发");
    let results = searcher.search(&terms, 10);

    assert!(!results.is_empty(), "搜索 'Rust 并发' 应该有结果");
    // 最相关的结果应该来自 concurrency.md
    let top_result = &results[0];
    assert!(
        top_result.path.to_string_lossy().contains("concurrency"),
        "搜索 'Rust 并发' 的顶部结果应来自 concurrency.md，实际：{}",
        top_result.path.display()
    );
}

// ---------------------------------------------------------------------------
// JSON 持久化往返测试
// ---------------------------------------------------------------------------

#[test]
fn test_json_roundtrip() {
    use rskb::index::storage::IndexStore;
    use tempfile::TempDir;

    let tmp = TempDir::new().expect("创建临时目录失败");
    let root = tmp.path();

    // 复制测试文件到临时目录
    let fixtures = fixtures_dir();
    for entry in std::fs::read_dir(&fixtures).expect("读取 fixtures 失败") {
        let entry = entry.expect("读取 entry 失败");
        let dest = root.join(entry.file_name());
        std::fs::copy(entry.path(), &dest).expect("复制文件失败");
    }

    // 建索引
    let options = BuildOptions {
        force: true,
        threads: 1,
    };
    let index = index::build_index(root, None, &options).expect("索引构建失败");

    // 保存
    let store = IndexStore::for_root(root);
    store.save(root, &index).expect("保存索引失败");
    assert!(store.exists());

    // 加载
    let loaded = store.load().expect("加载索引失败").expect("索引应存在");
    assert_eq!(loaded.index.doc_count(), index.doc_count());
    assert_eq!(loaded.index.token_count(), index.token_count());

    // 用加载的索引搜索应该得到相同结果
    let root_path = root.to_path_buf();
    let searcher = Searcher::new(loaded.index, Some(root_path));
    let parser = QueryParser::new();
    let terms = parser.parse("所有权");
    let results = searcher.search(&terms, 10);
    assert!(!results.is_empty());
}
