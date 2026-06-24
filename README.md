# rskb — Rust Search Knowledge Base

基于倒排索引 + TF-IDF 的本地知识库全文搜索 CLI 工具。

## 功能

- **全文索引**：扫描目录中的 `.md`、`.txt`、`.markdown` 文件，构建倒排索引
- **中英混合分词**：中文 Bigram（二元分词）+ 英文空格切分
- **TF-IDF 排序**：搜索结果按相关性得分降序排列
- **精确短语搜索**：用双引号括起，匹配连续相邻的词
- **并发索引构建**：多线程并行处理文件，加速大规模索引
- **增量更新**：基于文件修改时间（mtime）只重新索引变更的文件
- **ANSI 高亮**：搜索关键词终端高亮显示
- **JSON 输出**：`--json` 参数输出机器可读格式

## 安装

```bash
git clone <仓库地址>
cd rskb
cargo build --release
```

编译后的二进制文件位于 `target/release/rskb.exe`（Windows）或 `target/release/rskb`（Linux/macOS）。

## 使用方法

### 建立索引

```bash
# 扫描并索引当前目录
rskb index .

# 索引指定目录
rskb index ~/Documents/notes

# 强制全量重建
rskb index ./notes --force

# 指定线程数
rskb index ./notes --threads 8
```

索引文件默认保存在被索引目录下的 `.rskb_index.json`。

### 搜索

```bash
# 基本搜索（AND 语义）
rskb search Rust 所有权

# 精确短语搜索
rskb search "所有权系统"

# 限制结果数量
rskb search 并发 编程 --limit 5

# JSON 输出
rskb search Rust --json

# 指定索引文件路径
rskb search 关键词 --index /path/to/.rskb_index.json
```

### 查看索引状态

```bash
rskb status
rskb status --index /path/to/.rskb_index.json
```

## 项目结构

```
src/
├── main.rs              CLI 入口（clap 命令调度）
├── lib.rs               库入口
├── tokenizer/
│   └── mod.rs           分词模块（Tokenizer trait + Bigram + English）
├── index/
│   ├── mod.rs           倒排索引 + TF-IDF + 并发构建
│   └── storage.rs       JSON 持久化 + 增量更新
└── search/
    └── mod.rs           查询解析 + 检索 + 排序 + 高亮
tests/
├── integration_test.rs  集成测试
└── test_fixtures/       测试用文件
```

## 技术特性

| 特性 | 体现 |
|------|------|
| ownership / borrowing | 索引并发构建 `Arc` 共享；搜索时对索引的只读借用 |
| struct / enum | `InvertedIndex`、`QueryTerm::Single/Phrase` |
| trait | `Tokenizer` trait（Bigram + English 实现） |
| 泛型 | 索引合并函数泛型约束 |
| 生命周期 | `Tokenizer::tokenize<'a>` 零拷贝借用 |
| 错误处理 | 全链路 `Result` 传播，无 `unwrap` 滥用 |
| 并发 | `thread::spawn` + `mpsc::channel` + `Arc<Mutex<T>>` |

## 运行测试

```bash
cargo test
```

## 代码规范

```bash
cargo fmt
cargo clippy --all-targets
```
