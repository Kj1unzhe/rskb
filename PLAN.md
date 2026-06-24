# rskb — Rust 本地知识库搜索系统

> 期末大作业完整方案 · 单人项目

---

## 一、项目概述

**rskb**（Rust Search Knowledge Base）是一个基于命令行的本地知识库搜索系统。用户通过 `rskb` 命令扫描并索引本地 Markdown 和纯文本文件，随后通过关键词进行全文检索，结果按相关性（TF-IDF）排序并高亮展示。

### 核心体验

```
$ rskb index ./notes/
扫描 847 个文件... 完成 (3.2s)
  索引词条: 31,204
  文件总数: 847

$ rskb search "Rust 所有权"
🔍 搜索 "Rust 所有权" — 找到 3 个结果 (0.12s)

1. 📄 notes/rust-notes.md  (得分: 92.3)
   ...Rust 的**所有权**(ownership)系统是它最独特的特性...
   ...每个值在任意时刻只有一个**所有者**...

2. 📄 docs/chapter4.md  (得分: 78.1)
   ...本章介绍**所有权**与借用规则...

3. 📄 notes/learning-rust.md  (得分: 45.6)
   ...开始学习**Rust**基础语法...
```

---

## 二、设计决策

> 每个决策的详细理由见 `docs/adr/` 目录。

| # | 决策点 | 选择 | ADR |
|---|--------|------|-----|
| 1 | 交互界面 | CLI（clap derive） | [0002](./docs/adr/0002-cli-over-tui.md) |
| 2 | 索引模型 | 倒排索引 + TF-IDF 打分 | [0001](./docs/adr/0001-inverted-index-tfidf.md) |
| 3 | 分词策略 | 手写 Bigram（中文）+ 空格切分（英文），`Tokenizer` trait 抽象 | [0003](./docs/adr/0003-bigram-tokenizer.md) |
| 4 | 数据持久化 | JSON（serde） | — |
| 5 | 并发策略 | 多线程 + mpsc::channel（生产者-消费者模式） | — |
| 6 | 增量更新 | 基于 mtime 文件时间戳对比 | — |
| 7 | 查询语法 | 默认 AND + 双引号精确短语 | — |
| 8 | 文件格式 | `.md` + `.txt` | — |

---

## 三、CLI 命令设计

| 命令 | 用法 | 说明 |
|------|------|------|
| `index` | `rskb index <目录> [--force]` | 扫描目录建索引；`--force` 强制全量重建 |
| `search` | `rskb search <关键词...> [--limit N] [--json]` | 全文搜索；`--json` 输出机器可读格式 |
| `status` | `rskb status` | 查看索引统计信息 |

### 搜索语法

```
rskb search rust 所有权          # AND 语义：必须同时包含 "rust" 和 "所有权"
rskb search "所有权系统"          # 精确短语：词必须连续相邻出现
```

### 输出模式

- **人类可读**（默认）：ANSI 颜色高亮匹配词，显示得分 + 文件路径 + 上下文片段
- **JSON 输出**（`--json`）：结构化数据，方便管道处理

---

## 四、模块架构

```
rskb/
├── Cargo.toml
├── README.md
├── tests/
│   └── integration_test.rs           (~150 行)
├── test_fixtures/                    (测试用 Markdown/txt 文件)
├── docs/
│   └── adr/
│       ├── 0001-inverted-index-tfidf.md
│       ├── 0002-cli-over-tui.md
│       └── 0003-bigram-tokenizer.md
├── CONTEXT.md                        (领域术语表)
└── src/
    ├── main.rs                       (~300 行)
    ├── tokenizer/
    │   └── mod.rs                    (~200 行)
    ├── index/
    │   ├── mod.rs                    (~600 行)
    │   └── storage.rs                (~150 行)
    └── search/
        └── mod.rs                    (~350 行)
```

### 各模块职责

#### `main.rs` — CLI 入口

- 使用 `clap` derive 模式定义子命令（`Index`、`Search`、`Status`）
- 命令调度，将参数转发到对应模块
- 错误格式化输出（anyhow/color-eyre 风格）
- 进度提示

#### `tokenizer/` — 分词模块

- 定义 `Tokenizer` trait：
  ```rust
  pub trait Tokenizer {
      fn tokenize<'a>(&self, text: &'a str) -> Vec<&'a str>;
  }
  ```
- `BigramTokenizer`：对 CJK 字符区间应用二元切分
- `EnglishTokenizer`：按空格和标点切分英文
- `MixedTokenizer`：组合以上两者，识别字符区间后分发

#### `index/` — 索引模块

- **核心数据结构**：
  ```rust
  pub struct InvertedIndex {
      pub postings: HashMap<String, PostingList>,
      pub documents: Vec<DocumentMeta>,
  }
  pub struct PostingList {
      pub entries: Vec<PostingEntry>,
      pub df: usize,  // document frequency
  }
  pub struct PostingEntry {
      pub doc_id: usize,
      pub tf: usize,           // term frequency
      pub positions: Vec<usize>,  // for phrase query
  }
  pub struct DocumentMeta {
      pub path: PathBuf,
      pub mtime: SystemTime,
      pub token_count: usize,
  }
  ```
- **TF-IDF 计算**：`tf * log(N / df)`，搜索时对查询中所有词取加权和
- **并发构建**：`build_index(paths: Vec<PathBuf>) -> InvertedIndex`
  - 线程池（`thread::spawn`）并行读取和分词
  - 通过 `mpsc::channel` 发送分词结果给主线程
  - 主线程用 `Arc<Mutex<InvertedIndex>>` 合并

#### `index/storage.rs` — 持久化

- `IndexStore` struct 封装读写
- `save(&self, path: &Path)`：serde_json 序列化
- `load(path: &Path) -> Result<Self>`：反序列化
- 增量更新逻辑：对比 `DocumentMeta.mtime` 与文件系统当前时间戳

#### `search/` — 搜索模块

- `QueryParser`：将用户输入解析为 `Vec<QueryTerm>`
  ```rust
  pub enum QueryTerm {
      Single(String),
      Phrase(Vec<String>),
  }
  ```
- `Searcher::search(&self, query: &[QueryTerm], limit: usize) -> Vec<SearchResult>`
- 结果排序：TF-IDF 累加得分降序
- 片段提取：在文档中找到匹配位置，截取 ±30 字符窗口
- ANSI 高亮：用 owo-colors 或手写 ANSI 转义色码标记命中词

---

## 五、依赖 Crate

| crate | 版本 | 用途 |
|-------|------|------|
| `clap` | 4.x (derive) | CLI 参数解析 |
| `serde` + `serde_json` | 1.x | 索引 JSON 序列化/反序列化 |
| `owo-colors` | 3.x | ANSI 终端高亮 |

> 核心功能全部基于 Rust 标准库实现，最小化外部依赖。

---

## 六、Rust 特性覆盖清单

| 特性 | 在项目中的体现 |
|------|---------------|
| **ownership / borrowing** | 索引并发构建时 `Arc` 共享所有权；搜索时对索引的只读借用 |
| **struct** | `InvertedIndex`, `PostingList`, `PostingEntry`, `DocumentMeta`, `SearchResult` |
| **enum** | `QueryTerm::Single / Phrase` |
| **trait** | `Tokenizer` trait（两个实现：Bigram + English）；`Serialize / Deserialize` derive |
| **泛型** | 索引合并函数使用泛型约束 |
| **生命周期** | `Tokenizer::tokenize<'a>(&self, text: &'a str) -> Vec<&'a str>` |
| **Result 错误处理** | 文件 I/O、JSON、查询解析全链路 `Result` 传播，不滥用 `unwrap` |
| **并发** | `std::thread::spawn` + `mpsc::channel` + `Arc<Mutex<InvertedIndex>>` |
| **单元测试** | 分词器单元测试、TF-IDF 计算测试、查询解析测试 |
| **集成测试** | 端到端：创建测试文件 → 建索引 → 搜索 → 验证结果 |

---

## 七、开发计划（11 天）

| 阶段 | 天数 | 日期 | 任务 | 产出 |
|------|------|------|------|------|
| 1. 脚手架 | Day 1 | 6/24 | `cargo init`、目录结构、clap CLI 骨架、依赖配置 | 可运行的空 CLI |
| 2. 分词器 | Day 2-3 | 6/25-26 | `Tokenizer` trait、Bigram/English 实现、单元测试 | `tokenizer/` 完成 |
| 3. 索引引擎 | Day 4-6 | 6/27-29 | 倒排索引数据结构、TF-IDF、并发构建、JSON 持久化 | `index/` 完成（核心） |
| 4. 搜索引擎 | Day 7-8 | 6/30-7/1 | 查询解析、检索、排序、高亮、片段提取 | `search/` 完成 |
| 5. 集成完善 | Day 9 | 7/2 | `main.rs` 串联、增量索引、`--json`、status 命令 | 功能完整 |
| 6. 测试规范 | Day 10 | 7/3 | 集成测试、`cargo fmt`、`cargo clippy`、README | 达标 |
| 7. 视频报告 | Day 11 | 7/4 | 演示视频录制、实验报告撰写 | 提交就绪 |

> 实际截止日期为 **6 月 26 日**——请将上述计划整体前移，压缩并在剩余时间内完成。

---

## 八、测试策略

### 单元测试（各模块 `#[cfg(test)]` 块）

| 模块 | 测试内容 |
|------|---------|
| `tokenizer` | Bigram 中文切分正确性、英文空格切分、空文本、纯符号、中英混合 |
| `index` | 单文档建索引、多文档合并、TF 计算、IDF 计算、并发索引线程安全 |
| `search` | 查询解析（AND、短语）、结果排序验证、片段边界处理、空结果 |
| `storage` | JSON 往返一致性、损坏文件错误处理、空索引序列化 |

### 集成测试（`tests/integration_test.rs`）

1. 在 `test_fixtures/` 下准备 5-10 个测试文件
2. 端到端流程：`rskb index test_fixtures/ && rskb search "测试词"`
3. 增量更新：修改一个文件后重新 index，验证旧文件不重扫
4. 短语搜索：验证 `"相邻短语"` 能命中、`"不存在的短语"` 返回空
5. `--json` 输出格式验证

---

## 九、提交清单

- [ ] 完整项目源码（不含 `target/`）
- [ ] 实验报告（按模板撰写）
- [ ] 演示视频（≤5 分钟，含功能演示 + 核心实现简介）
- [ ] README.md（使用方法、编译运行方式、依赖说明）
- [ ] 通过 `cargo fmt` 和 `cargo clippy`
