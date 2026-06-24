# 演示视频脚本（≤5 分钟）

> 在项目根目录 `d:\rust期末大作业` 下录制。录制前先 `cargo build --release`。

---

## 第 1 步：开场（30 秒）

**录屏**：展示项目文件结构
```bash
ls src/ src/tokenizer/ src/index/ src/search/
```

**口播要点**：大家好，我的期末大作业是 rskb——用 Rust 实现的本地知识库搜索系统。下面展示功能。项目分四个模块：分词器、索引引擎、搜索引擎、CLI 入口。两千行代码，34 个测试全部通过。

---

## 第 2 步：建索引（50 秒）

**录屏**：
```bash
# 进入演示数据目录
cd demo_notes
ls

# 建索引
../target/release/rskb index .
```

**看到输出后**：
```bash
# 看看索引文件的内容（翻前几行）
head -20 .rskb_index.json
```

**口播要点**：扫描目录内 4 个 md 和 txt 文件，并发建立倒排索引。索引引擎使用多线程——`Arc<Mutex<Vec>>` 共享工作队列，worker 线程竞争读取文件、分词，通过 `mpsc::channel` 传回结果。索引持久化为 JSON 文件，方便调试和二次处理。

---

## 第 3 步：中文搜索（50 秒）

**录屏**：
```bash
# 普通搜索
../target/release/rskb search 所有权

# 精确短语搜索
../target/release/rskb search "所有权规则"
```

**口播要点**：搜索"所有权"三个字，先经过 Bigram 分词变成"所有"和"有权"，AND 语义查到排索引、TF-IDF 打分排序。rust-ownership.md 排第一——它包含所有权内容最多。双引号精确短语搜索要求这些词在原文中连续相邻出现，利用索引中存储的 positions 位置信息验证。

---

## 第 4 步：混合搜索 + JSON（40 秒）

**录屏**：
```bash
# 中英混合
../target/release/rskb search 性能

# JSON 输出
../target/release/rskb search 并发 --json
```

**口播要点**：中文 Bigram 和英文空格切分共用一个 `Tokenizer` trait，这是项目中最能体现 Rust trait 系统的地方。BigramTokenizer 和 EnglishTokenizer 各自实现 trait，组合成分词器。`--json` 支持机器可读输出，可以被管道或脚本消费。

---

## 第 5 步：增量更新（40 秒）

**录屏**：
```bash
# 手动追加一行新内容
echo "Rust编译器优化做得非常出色，生成的二进制速度很快。" >> backend-notes.txt

# 再次建索引——不会重新扫描所有文件
../target/release/rskb index .

# 验证新内容可搜到
../target/release/rskb search 编译器
```

**口播要点**：对比文件修改时间戳，未变化的文件跳过。利用 `std::fs::metadata` 获取 mtime，只重新索引变更文件和新增文件。`--force` 参数可以强制全量重建。

---

## 第 6 步：展示关键代码（70 秒）

切换到编辑器，展示三个核心片段：

**片段 A：分词 trait**（`src/tokenizer/mod.rs`）
```rust
pub trait Tokenizer {
    fn tokenize<'a>(&self, text: &'a str) -> Vec<Cow<'a, str>>;
}
```
口播：trait 定义分词接口，返回 `Cow<str>` 兼顾零拷贝和自有数据。生命周期 `'a` 标注让返回值可以借用输入文本。

**片段 B：倒排索引结构**（`src/index/mod.rs`）
```rust
pub struct InvertedIndex {
    pub postings: HashMap<String, PostingList>,
    pub documents: Vec<DocumentMeta>,
}
pub struct PostingEntry {
    pub doc_id: usize,
    pub tf: usize,
    pub positions: Vec<usize>,
}
```
口播：倒排索引就是一个 HashMap——从 token 快速映射到包含它的文档列表。每个 entry 存文档 ID、词频和出现位置。TF-IDF 公式：tf 除以文档长度，乘以 log(总文档数/df)。

**片段 C：并发构建**（`src/index/mod.rs` 中间部分）
```rust
let work_queue = Arc::new(Mutex::new(files_to_index));
// ... thread::spawn(move || loop { ... })
let (tx_results, rx_results) = mpsc::channel();
```
口播：线程安全由类型系统在编译时保证——`Arc` 共享所有权、`Mutex` 互斥访问、channel 消息传递。Rust 编译器会在编译期检查所有数据竞争可能。

---

## 第 7 步：收尾（20 秒）

**口播**：项目通过了 cargo fmt、cargo clippy 零警告、34 个单元和集成测试。核心用到的 Rust 特性包括：trait 抽象、泛型、生命周期标注、Result 错误处理、多线程并发。谢谢老师！

---

## 时间分配

| 步骤 | 时间 | 内容 |
|------|------|------|
| 1 开场 | 30s | 项目概况 |
| 2 建索引 | 50s | index + 展示 JSON |
| 3 中文搜索 | 50s | search + 短语 |
| 4 混合+JSON | 40s | 中英混合 + --json |
| 5 增量更新 | 40s | 修改文件 + 增量 |
| 6 关键代码 | 70s | trait/索引/并发 |
| 7 收尾 | 20s | 总结 |
| **合计** | **5min** | |
