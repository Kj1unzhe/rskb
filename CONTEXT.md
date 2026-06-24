# CONTEXT — rskb 领域术语表

> 本文档定义项目中的核心术语，不含实现细节。
> 实现决策请见 `PLAN.md` 和 `docs/adr/`。

---

## 核心实体

### Document
一份被索引的文件（`.md` 或 `.txt`）。每个 Document 有路径、修改时间戳、分词后的 token 总数。

### Corpus
所有已索引 Document 的集合。搜索的范围就是 Corpus。

### Token
分词后产生的最小可搜索单元。对英文是一个单词（如 `ownership`），对中文是一个 Bigram（如 `所有`）。

### Inverted Index（倒排索引）
一个从 Token 到 Posting List 的映射。给定一个 Token，倒排索引立刻返回"哪些 Document 包含它"以及每个 Document 中的词频和位置。

### Posting List
某个 Token 对应的文档列表。每条记录包含：所在的 Document ID、该 Token 在该文档中出现的次数（TF）、出现位置列表。

### TF-IDF
**Term Frequency – Inverse Document Frequency**。衡量一个 Token 对某个 Document 重要程度的打分算法。核心思想：出现次数多 → 重要（TF）；但如果是常见词（很多文档都有）→ 不重要（IDF）。

### Query（查询）
用户输入的一条搜索。可能包含多个 Token（默认 AND 关系）或一个精确短语（用双引号括起）。

### Phrase Query（精确短语查询）
要求多个 Token 在 Document 中**连续相邻出现**的查询。例如 `"Rust 所有权系统"` 必须三个 Token 按顺序相邻。

### Snippet（片段）
搜索结果中展示的一段 Document 原文摘录。围绕匹配位置截取上下文窗口（±30 字符），匹配词用 ANSI 高亮标记。

---

## 核心操作

### Indexing（建索引）
扫描指定目录下所有支持格式的文件，对每个文件分词，构建倒排索引的过程。可以是全量重建（`--force`）或增量更新（基于 mtime 对比）。

### Tokenization（分词）
将原始文本拆解为 Token 序列的过程。本项目对中英文采用不同的切分策略：英文按空格/标点边界切分，中文按连续 2 字符 Bigram 滑动窗口切分。

### Search（搜索）
接收用户查询 → 解析 → 查倒排索引 → 计算 TF-IDF 得分 → 排序 → 提取片段 → 返回结果的全流程。

### Incremental Update（增量更新）
对比已索引 Document 的 mtime 与文件系统当前 mtime，只重新索引发生变化的文件，追加新文件，清理已删除文件。

---

## 术语对应映射

| 项目术语 | 通用搜索领域术语 |
|----------|-----------------|
| Document | Document |
| Corpus | Corpus / Collection |
| Token | Term / Token |
| Inverted Index | Inverted Index |
| Posting List | Postings / Inverted List |
| Tokenization | Tokenization / Segmentation |
| TF-IDF | TF-IDF |
| Query | Query |
| Phrase Query | Phrase Query / Exact Phrase |
