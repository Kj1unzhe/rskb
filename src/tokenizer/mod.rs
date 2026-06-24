//! 分词模块：将文本拆解为可搜索的 Token 序列。
//!
//! 提供 `Tokenizer` trait 和两种实现：
//! - [`BigramTokenizer`]：对 CJK 字符用二元滑动窗口切分
//! - [`EnglishTokenizer`]：按空格和标点切分英文单词
//! - [`MixedTokenizer`]：组合以上两者，自动识别字符区间

use std::borrow::Cow;

/// 分词器 trait。
///
/// 实现者负责将输入文本拆分为 Token 序列。
/// 返回的 Token 是对原文本的借用（零拷贝），
/// 或是在需要标准化时的 `Cow`。
pub trait Tokenizer {
    /// 将文本分词，返回 Token 列表。
    fn tokenize<'a>(&self, text: &'a str) -> Vec<Cow<'a, str>>;
}

// ---------------------------------------------------------------------------
// Bigram tokenizer — 对 CJK 字符做二元分词
// ---------------------------------------------------------------------------

/// 对连续汉字做二元分词（Bigram）的分词器。
///
/// 非 CJK 字符（英文、数字、空白）保留下一步处理。
/// 实际上 `BigramTokenizer` 只处理 CJK 字符区间，
/// 其他字符按原样保留为独立 token。
///
/// # Examples
///
/// ```
/// use rskb::tokenizer::{Tokenizer, BigramTokenizer};
///
/// let t = BigramTokenizer;
/// let tokens = t.tokenize("所有权");
/// assert_eq!(tokens.len(), 2); // "所有", "有权"
/// ```
pub struct BigramTokenizer;

impl Tokenizer for BigramTokenizer {
    fn tokenize<'a>(&self, text: &'a str) -> Vec<Cow<'a, str>> {
        let chars: Vec<char> = text.chars().collect();
        let mut tokens = Vec::new();

        if chars.is_empty() {
            return tokens;
        }

        let mut i = 0;
        while i < chars.len() {
            if is_cjk(chars[i]) {
                // 贪婪收集连续 CJK 字符，然后做 Bigram
                let start = i;
                while i < chars.len() && is_cjk(chars[i]) {
                    i += 1;
                }
                let cjk_slice: Vec<char> = chars[start..i].to_vec();
                let cjk_str: String = cjk_slice.iter().collect();
                // 将所有权暂存在堆上，后面用 Cow::Owned
                for j in 0..cjk_slice.len().saturating_sub(1) {
                    let bigram: String = cjk_slice[j..j + 2].iter().collect();
                    tokens.push(Cow::Owned(bigram));
                }
                // 如果只有一个 CJK 字符，保留它自己
                if cjk_slice.len() == 1 {
                    tokens.push(Cow::Owned(cjk_str));
                }
            } else {
                // 非 CJK 跳过（留给 EnglishTokenizer 处理）
                i += 1;
            }
        }

        tokens
    }
}

// ---------------------------------------------------------------------------
// English tokenizer — 按空格/标点切词
// ---------------------------------------------------------------------------

/// 对英文文本按单词边界切分的分词器。
///
/// 按空白和标点分割，保留字母、数字、连字符组成的词。
/// 统一转为小写。
///
/// # Examples
///
/// ```
/// use rskb::tokenizer::{Tokenizer, EnglishTokenizer};
///
/// let t = EnglishTokenizer;
/// let tokens = t.tokenize("Hello, Rust world!");
/// // ["hello", "rust", "world"]
/// assert!(tokens.contains(&std::borrow::Cow::Borrowed("hello")));
/// ```
pub struct EnglishTokenizer;

impl Tokenizer for EnglishTokenizer {
    fn tokenize<'a>(&self, text: &'a str) -> Vec<Cow<'a, str>> {
        let mut tokens = Vec::new();
        let mut word_start: Option<usize> = None;

        for (i, ch) in text.char_indices() {
            if ch.is_alphanumeric() || ch == '-' || ch == '\'' {
                if word_start.is_none() {
                    word_start = Some(i);
                }
            } else {
                if let Some(start) = word_start {
                    let word = &text[start..i];
                    if !word.is_empty() && !is_stop_pattern(word) {
                        tokens.push(Cow::Owned(word.to_lowercase()));
                    }
                    word_start = None;
                }
            }
        }

        // 处理末尾单词
        if let Some(start) = word_start {
            let word = &text[start..];
            if !word.is_empty() && !is_stop_pattern(word) {
                tokens.push(Cow::Owned(word.to_lowercase()));
            }
        }

        tokens
    }
}

// ---------------------------------------------------------------------------
// Mixed tokenizer — 中英混合分词
// ---------------------------------------------------------------------------

/// 组合分词器：对中文做 Bigram，英文按单词切分。
///
/// 先将文本按字符区间分类，分别交给对应的分词器处理，
/// 结果按原始顺序合并。
pub struct MixedTokenizer;

impl MixedTokenizer {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MixedTokenizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Tokenizer for MixedTokenizer {
    fn tokenize<'a>(&self, text: &'a str) -> Vec<Cow<'a, str>> {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return Vec::new();
        }

        let mut tokens = Vec::new();
        let mut i = 0;

        while i < chars.len() {
            if is_cjk(chars[i]) {
                // 收集连续 CJK 字符
                let start = i;
                while i < chars.len() && is_cjk(chars[i]) {
                    i += 1;
                }
                let cjk_slice: &[char] = &chars[start..i];
                // Bigram
                for j in 0..cjk_slice.len().saturating_sub(1) {
                    let bigram: String = cjk_slice[j..j + 2].iter().collect();
                    tokens.push(Cow::Owned(bigram));
                }
                if cjk_slice.len() == 1 {
                    let s: String = cjk_slice.iter().collect();
                    tokens.push(Cow::Owned(s));
                }
            } else if chars[i].is_whitespace() {
                i += 1; // 跳过空白
            } else {
                // 非 CJK 非空白：当作英文单词处理
                let start = i;
                while i < chars.len() && !is_cjk(chars[i]) && !chars[i].is_whitespace() {
                    i += 1;
                }
                let word_chars = &chars[start..i];
                let word: String = word_chars.iter().collect();
                // 去掉首尾标点
                let trimmed = trim_punctuation(&word);
                if !trimmed.is_empty() && !is_stop_pattern(trimmed) {
                    tokens.push(Cow::Owned(trimmed.to_lowercase()));
                }
            }
        }

        tokens
    }
}

// ---------------------------------------------------------------------------
// 辅助函数
// ---------------------------------------------------------------------------

/// 判断字符是否在 CJK Unified Ideographs 范围内。
fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{4E00}'..='\u{9FFF}'   // CJK Unified Ideographs
        | '\u{3400}'..='\u{4DBF}' // CJK Unified Ideographs Extension A
        | '\u{F900}'..='\u{FAFF}' // CJK Compatibility Ideographs
    )
}

/// 去掉首尾标点符号。
fn trim_punctuation(s: &str) -> &str {
    s.trim_matches(|c: char| !c.is_alphanumeric() && c != '-')
}

/// 判断是否为无意义的"停用模式"（纯标点、太短等）。
fn is_stop_pattern(s: &str) -> bool {
    s.len() < 2 && s.chars().all(|c| !c.is_alphanumeric())
        || s.chars()
            .all(|c| matches!(c, '-' | '\'' | '.' | ',' | '!' | '?' | ':' | ';'))
}

// ---------------------------------------------------------------------------
// 单元测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn as_strings(tokens: &[Cow<'_, str>]) -> Vec<String> {
        tokens.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn test_bigram_basic() {
        let t = BigramTokenizer;
        let result = as_strings(&t.tokenize("所有权"));
        assert!(result.contains(&"所有".to_string()));
        assert!(result.contains(&"有权".to_string()));
    }

    #[test]
    fn test_bigram_single_char() {
        let t = BigramTokenizer;
        let result = as_strings(&t.tokenize("的"));
        assert_eq!(result, vec!["的"]);
    }

    #[test]
    fn test_bigram_empty() {
        let t = BigramTokenizer;
        let result = t.tokenize("");
        assert!(result.is_empty());
    }

    #[test]
    fn test_bigram_two_char() {
        let t = BigramTokenizer;
        let result = as_strings(&t.tokenize("测试"));
        assert_eq!(result, vec!["测试"]);
    }

    #[test]
    fn test_english_basic() {
        let t = EnglishTokenizer;
        let result = as_strings(&t.tokenize("Hello World"));
        assert_eq!(result, vec!["hello", "world"]);
    }

    #[test]
    fn test_english_punctuation() {
        let t = EnglishTokenizer;
        let result = as_strings(&t.tokenize("Rust's ownership — it is great!"));
        assert!(result.contains(&"rust's".to_string()));
        assert!(result.contains(&"ownership".to_string()));
        assert!(result.contains(&"great".to_string()));
    }

    #[test]
    fn test_english_case_insensitive() {
        let t = EnglishTokenizer;
        let result = as_strings(&t.tokenize("RUST rust Rust"));
        assert_eq!(result, vec!["rust", "rust", "rust"]);
    }

    #[test]
    fn test_mixed_chinese_english() {
        let t = MixedTokenizer::new();
        let result = as_strings(&t.tokenize("Rust所有权系统"));
        // 应该有英文 token + 中文 bigram
        assert!(result.contains(&"rust".to_string()));
        assert!(result.contains(&"所有".to_string()));
        assert!(result.contains(&"有权".to_string()));
        assert!(result.contains(&"权系".to_string()));
        assert!(result.contains(&"系统".to_string()));
    }

    #[test]
    fn test_mixed_with_whitespace() {
        let t = MixedTokenizer::new();
        let result = as_strings(&t.tokenize("学习 Rust 语言"));
        assert!(result.contains(&"学习".to_string()));
        assert!(result.contains(&"rust".to_string()));
        assert!(result.contains(&"语言".to_string()));
    }

    #[test]
    fn test_cjk_detection() {
        assert!(is_cjk('所'));
        assert!(is_cjk('有'));
        assert!(is_cjk('权'));
        assert!(!is_cjk('a'));
        assert!(!is_cjk('1'));
        assert!(!is_cjk(' '));
    }

    #[test]
    fn test_trim_punctuation_basic() {
        assert_eq!(trim_punctuation("hello,"), "hello");
        assert_eq!(trim_punctuation("(world)"), "world");
        assert_eq!(trim_punctuation("rust"), "rust");
    }
}
