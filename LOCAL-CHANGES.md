# LOCAL-CHANGES — Sampan Pro 对 kensaku 的本地改动台账

基线：上游 `yjid/kensaku`（MIT），锁定提交 `2217a3050f5e7806ce9e05c15e91660e7ceeb4bc`（master，无 tag）。
本仓库是 fork `HolyMelody/kensaku`，改动全部落在分支 `sampan/pro`（各 WP 在 `sampan/wp1..wp5` 上提交后 `--no-ff` 合入）。
改动口径：不改排序语义、不改索引大结构；只做「默认值 + 配置项 + 少量接线」，每条可回滚、可重放。

回滚方式统一两种：

- 单条回滚：`git revert <SHA>`（推荐，保留历史痕迹）
- 整栈回滚：`git reset --hard 2217a3050f5e7806ce9e05c15e91660e7ceeb4bc`

重放方式：`git checkout sampan/pro && git checkout -b <新分支> 2217a30 && git cherry-pick <SHA...>`（按本文件顺序）。

---

## LC-01 资源档位：OCR 默认关、名字检索线程池、自动更新默认关

- **提交**：`40a8bd4` `sampan: resource tiers: OCR off by default, name-search thread pool, auto-update off`
- **目的**：在 16 GB 内存、日常常驻的机器上当「低占用常驻搜索」用。OCR 是最大的内存与 CPU 尖峰来源（PP-OCR 常驻 + 单页解码），自动更新会在后台偷带宽和磁盘，名称模糊检索会自己 `par_iter` 铺满所有核。三者默认收窄，需要时再开。
- **文件**：
  - `src-tauri/src/config.rs`：`ocr_enabled` 默认 `false`；新增 `name_search_threads`（serde 默认 `default_name_search_threads()` = `(available_parallelism/2).clamp(4,8)`，生效处再 `clamp(1,8)`）；`auto_update` / `auto_install_updates` 默认 `false`；`CURRENT_CONFIG_VERSION` 7 → 8，新增 v8 一次性迁移（把两个自动开关写成 `false`）。
  - `src-tauri/src/search/fuzzy.rs`：新增进程级专用 rayon 线程池 + `set_name_search_threads(n)`，模糊检索改用该池而不是全局池。
  - `src-tauri/src/util/budget.rs`：新增 768 MiB 解码预算断言（对既有 `DEFAULT_DECODE_BUDGET_BYTES` 的行为做固化）。
  - `src-tauri/src/{lib.rs,commands.rs,agent/mod.rs,indexer/mod.rs}`：把配置里的线程数与 `set_ocr_enabled` 同点下发。
  - `src/App.tsx`（`auto_update !== true`）、`src/components/SettingsModal.tsx`（缺省 `?? false`）、`src/dev/mockTauri.ts`：前端按「未设置即关」解释两个自动开关。
  - `docs/CONFIG.md`：文档同步。
- **验证**：
  - `cargo test --no-default-features --lib config::` 全绿；`config::tests::name_search_threads_default_in_range_and_round_trips`、`auto_update_default_and_roundtrip`、`default_config_is_current_version_and_dark`。
  - 运行期：新配置目录首次启动生成的 `config.json` 里 `ocr_enabled=false`、`auto_update=false`、`auto_install_updates=false`、`config_version=8`、`name_search_threads` 落在 4–8。
  - 旧配置迁移：把 `config_version` 写成 7、两个开关写成 `true`，启动后一次性变成 `false` 且版本升 8；再手工改回 `true` 并重启，保持 `true`（不再被覆盖）。
- **回滚**：`git revert 40a8bd4`。回滚后 `ocr_enabled` 恢复上游默认（开），线程池配置项消失，`config_version` 回 7（旧配置不会被改写）。

## LC-02 证据字段：score_breakdown / match_spans / match_location

- **提交**：`a121112` `sampan: evidence fields: score breakdown, match spans, match location`
- **目的**：AI 侧（MCP）与 UI 侧需要「为什么这条命中、命中在哪」。只读附加字段，不参与打分，不改变排序结果。
- **文件**：
  - `src-tauri/src/search/mod.rs`：`SearchResult` 新增三个 `#[serde(default)]` 字段（`score_breakdown`、`match_spans`、`match_location`）；`finalize_score` 拆成 `finalize_score_breakdown`（旧函数保留为薄包装，权重与顺序一字未改）；新增 `char_offset` / `name_path_spans` 等辅助。
  - `src-tauri/src/indexer/content.rs`：新增 `locate_in_text`（1 起行列，识别 `--- Page N ---` / `--- Slide N ---` 标记）与 `snippet_hit`。
  - `src-tauri/src/agent/mcp.rs`：`run_search` / `run_search_keyset` 输出三个字段。
  - `docs/AGENTS.md`：字段说明。
- **验证**：
  - `cargo test --no-default-features --lib search::` 全绿。
  - 冒烟（`kensaku-notes/smoke_kensaku.py`）：对同一查询断言 `sum(score_breakdown.values()) == final_score == score`；`match_location` 的行列与实际文件行 2 列 6 一致；`match_spans` 取回的 `text[start..end]` 等于被检索词。
- **回滚**：`git revert a121112`。回滚后 `SearchResult` 不再有这三个字段；MCP 输出退回上游形态（不破坏既有客户端，因为是新增字段）。

## LC-03 简繁互查（查询侧双向扩展）

- **提交**：`3ce4d94`（模块）、`85aeef2`（接线 + 开关）
- **目的**：中文用户搜「报告」要能命中「年度報告.txt」，反之亦然。索引侧做折叠会让 CJK 索引膨胀 9.73×（`docs/BENCHMARKS.md:223` 实测），因此只在查询侧扩。
- **文件**：
  - `src-tauri/src/query/han_variants.rs`（新增）：`has_han` / `char_variants` / `expand_term`（笛卡尔积、去重、确定性排序、上限 16、永不返回原文）。
  - `src-tauri/src/query/data/han_variants.tsv`（新增）：6,887 条单字对，57,213 B，SHA-256 `27c0bf3be671db76a6c07588d94d5c02f223b984fa39ad16561b3633b2ccf464`；由 OpenCC `STCharacters.txt` / `TSCharacters.txt` 过滤「单字 key → 单值单字」后双向去重合并（见 `THIRD-PARTY-NOTICES.md`，Apache-2.0）。
  - `src-tauri/src/query/mod.rs`：一行 `pub mod han_variants;`。
  - `src-tauri/src/indexer/content.rs::search_groups_filtered`：每个 BM25 group 的字面查询作为第一个 `Should`，变体 OR 进去（`near[..]` 组跳过，避免改变近似语义）；空变体时仍是单个 `Occur::Must`，与原行为等价。
  - `src-tauri/src/search/mod.rs`：模糊层把变体命中追加在字面命中之后（每查询 `MAX_VARIANT_SCANS = 8`），不改变相对顺序。
  - `src-tauri/src/config.rs`：新增 `han_variants_enabled`（`#[serde(default = "default_true")]`，默认 `true`，旧配置无键即视为开）。
- **验证**：
  - `cargo test --no-default-features --lib query::han_variants` + `indexer::content` 相关用例。
  - 冒烟：`报告` 命中 `年度報告-草稿.txt`；`報告` 命中 `data.txt` 正文里的「报告」；把 `han_variants_enabled` 置 `false` 后两个方向都落空，恢复后重新命中。
- **回滚**：`git revert 85aeef2 3ce4d94`。数据表是新增文件，回滚不触碰用户数据。

## LC-04 拼音匹配（懒加载附加表）

- **提交**：`01f3b6d`（模块）、`85aeef2`（接线 + 开关 + stale 判定修复）
- **目的**：中文文件名要能用 `niandubaogao` / `ndbg` 找到。不扩 `FileEntry`、不常驻大表，按索引 generation 懒建、索引变了自动重建。
- **文件**：
  - `src-tauri/src/search/pinyin.rs`（新增）：`PinyinIndex`（`full` / `initials` 两张表 + `generation` + 条目切片身份 `source_ptr`/`source_len`）、`CACHE: OnceLock<Mutex<Option<PinyinIndex>>>`、`is_pinyin_query`（trim 后 2..=40、全 ASCII 字母数字、至少一个字母）、`search_pinyin`（全拼子串 + 首字母前缀）。
  - `src-tauri/Cargo.toml`：新增 `pinyin = { version = "0.11", default-features = false, features = ["plain"] }`（零传递依赖，MIT）。
  - `src-tauri/src/search/mod.rs`：`pub mod pinyin;` + 模糊层在 `is_pinyin_query` 时调 `search_pinyin`，命中经 `candidate_set` 过滤后追加在字面/变体命中之后（不改相对顺序）。
  - `src-tauri/src/config.rs`：新增 `pinyin_search_enabled`（默认 `true`）。
- **踩过的坑（修复已含在本条内）**：`stale` 原只看 `generation`，而测试里多个独立 `MetadataStore` 会共用同一个 generation 数字，导致复用上一张表、新用例返回空。修法是让条目切片身份（`as_ptr()` + `len()`）也参与 stale 判定。
- **验证**：
  - `cargo test --no-default-features --lib search::tests::pinyin_query_matches_chinese_names_by_full_pinyin_and_initials`（这条正是上面那个 bug 的回归测试）。
  - 冒烟：`niandubaogao`、`ndbg` 命中 `年度报告-草稿.txt`；`hyjy`、`huiyijiyao` 命中 `会议纪要.txt`；`pinyin_search_enabled=false` 后均落空，恢复后重新命中。
- **回滚**：`git revert 85aeef2 01f3b6d`，并从 `src-tauri/Cargo.toml` 移除 `pinyin` 依赖（revert 会一并处理 `Cargo.lock`）。

## LC-05 阅读账本 MCP 工具

- **提交**：`521c69b` `sampan: reading ledger MCP tools (checkpoint + summary)`
- **目的**：让 AI 侧能「接着读」一篇长文并留下摘要，而不是每次从头 `read_document`。账本独立成模块，不动索引与搜索。
- **文件**：
  - `src-tauri/src/agent/ledger.rs`（新增）：账本落 `<config_dir>/reading_ledger.json`，结构 `{version:1, entries:{path:{path, offset, total_chars, note, updated_at, summaries:[{start,end,summary,created_at}]}}}`，写入走「临时文件 + rename」原子替换。
  - `src-tauri/src/agent/mcp.rs`：新增 5 个工具 `read_document` / `save_reading_checkpoint` / `get_reading_checkpoint` / `list_reading_checkpoints` / `save_reading_summary`；`read_document` 返回 `{path, offset, next_offset, total_chars, line_start, line_end, page, text, truncated, has_more, token_budget}`；全部经 `agent_read_allowed(agent_scoped_roots, excluded_extensions, path)` + `contains_path` 校验。
  - `src-tauri/src/agent/mod.rs`：一行 `pub mod ledger;`。
  - `docs/AGENTS.md`：新增 Reading ledger 一节。
- **验证**：
  - `cargo test --no-default-features --lib agent::` 全绿（含 `read_document_returns_resumable_segment`；注意 `total_chars` 以**提取文本**为准，`mcp.rs::extract_text` 会 trim，所以 1,560 字节的文件报 1,559 字符是正确行为）。
  - 冒烟：`tools/list` 能列出这 5 个工具；`read_document` 分页把 `offset` 递进后拼回的全文与源文件一致；`save → get → list → summary` 往返；`read_snippet` 可取回命中的原文。
- **回滚**：`git revert 521c69b`。账本文件在用户配置目录里，回滚不会删除它（下次启动不再读写）。

## LC-06 主控接线与开关

- **提交**：`85aeef2` `sampan: wire han-variant expansion and pinyin tier into search; add switches`
- **目的**：把 LC-03 / LC-04 的模块真正接进检索链路，并给两个新行为各留一个开关，便于 A/B 与快速关停。
- **文件**：见 LC-03 / LC-04 逐条；另加 `docs/CONFIG.md` 的开关说明与 `docs/AGENTS.md` 的行为说明。
- **验证**：`cargo check --tests` 通过；冒烟里「开关关掉后失效并恢复」两段覆盖这条的唯一新增分支。
- **回滚**：`git revert 85aeef2`（会把两个开关和接线一并退回，LC-03/LC-04 的模块代码保留但不再被调用）。

## LC-07 工具链：vendor paddleocr 去掉 cdylib（Windows-GNU 链接兜底）

- **提交**：`25c5d03` `sampan: vendor paddleocr: drop cdylib crate-type for windows-gnu link`
- **目的**：`x86_64-pc-windows-gnu` 下 `ld.exe` 报 `error: export ordinal too large: 78251`——该 vendored crate 同时被以 `--crate-type lib --crate-type cdylib --crate-type staticlib` 编译，而调用链里没有任何 crate 需要那个 DLL（`ffi` feature 未启用），`cdylib` 是纯多余产物。MSVC 主路径不受影响。
- **文件**：`src-tauri/vendor/paddleocr_rs_onnx/Cargo.toml`，`[lib] crate-type` 由 `["lib","cdylib","staticlib"]` 改为 `["lib","staticlib"]`，并加中文注释说明原因与「启用 `ffi` 的调用方请自行加回 `cdylib`」。
- **验证**：GNU 下 `cargo build --manifest-path cli/Cargo.toml` 退出码 0（`kensaku-notes/cli-build3.log`）。
- **回滚**：`git revert 25c5d03`。
- **注意**：本条只是兜底。产品主路径是 MSVC（`1.100.1-x86_64-pc-windows-msvc`），GNU 产物在本机启动即 `0xC0000139 STATUS_ENTRYPOINT_NOT_FOUND`，不作交付物。

---

## LC-08 索引范围与数据目录（WP6）

- **提交**：见下方「WP6–WP9 合并提交」
- **目的**：默认不要整盘扫，也不要把索引默认堆在快满的系统盘；首次启动时按磁盘余量把数据目录引到空间更大的盘。
- **文件**：
  - `src-tauri/src/util/disk.rs`（新增）：`free_bytes`（Windows `GetDiskFreeSpaceExW`/`A`，unix `statvfs`）、`candidate_volumes`、`MIN_SYSTEM_FREE_BYTES = 10 GiB`、纯函数 `preferred_data_dir`，含 5 个单测。
  - `src-tauri/src/util/mod.rs`：注册 `disk`。
  - `src-tauri/src/config.rs`：默认排除表补 Windows/Program Files/ProgramData/`$Recycle.Bin`/System Volume Information/Recovery/PerfLogs/WinSxS/Installer/Package Cache/CrashDumps/INetCache/Temporary Internet Files 与 `.nuget/.conda/.terraform/.angular/.parcel-cache/.dart_tool`；`config_dir()` 在「首次新建且系统盘可用 < 10 GiB」时改用 `<最大非系统卷>\KensakuData`，已有数据目录不动只 `warn_if_data_drive_is_tight`（< 2 GiB 告警）；`CURRENT_CONFIG_VERSION` 8 → 9，并有 v9 一次性迁移。
- **验证**：`cargo test --lib util::disk` 5 条全绿；`kensaku-cli state --json` 的 `index_bytes` 等字段。
- **回滚**：`git revert <WP6–9 提交>`。

## LC-09 资源档位（WP7）

- **目的**：16 GB 常驻机器上默认低占用。
- **文件**：
  - `src-tauri/src/util/budget.rs`：`DEFAULT_DECODE_BUDGET_BYTES` 768 → 512 MiB（对应测试改名 `decode_budget_is_512_mibibytes`）。
  - `src-tauri/src/indexer/extract/mod.rs`：`extraction_concurrency_for(c) = c.saturating_sub(2).clamp(2,4)`；ZIP magic 但扩展名未知时由 `Docx` 改判 `Unknown`（压缩包不再被当文档解析）。
  - `src-tauri/src/config.rs`：`semantic_enabled` 默认 `false`；新增 `pause_indexing_on_battery`（默认 `true`）；`content_max_file_size_mb` 默认 100 → 50。
  - `src-tauri/src/indexer/mod.rs`：`pace_on_battery` 增加 cancel 参数，电池时真正暂停（2 s 切片轮询）。
- **回滚**：同 LC-08。

## LC-10 AI 入口适配（WP8）

- **文件**：
  - `src-tauri/src/config.rs`：新增 `agent_scoped_roots`（默认 home），v9 迁移为空 scope 补 home。
  - `src-tauri/src/cli.rs`：新增 `kensaku-cli index [--json] [--timeout SECONDS]`——无窗口、无 daemon 的一次性索引子命令（`IndexerManager::new(config)` + `state_json()`；完成判定 `is_indexing=false`、非提取中且 `content_indexed` 连续两次不变；默认 1800 s 超时）；USAGE 同步。
- **回滚**：同 LC-08。

## LC-11 体积健康检查（WP9）

- **文件**：
  - `src-tauri/src/indexer/metadata_db.rs`：`MetadataDb::bloat_free_bytes()`（`PRAGMA page_size × freelist_count`，`try_lock` 拿不到锁返回 0，不阻塞状态查询）。
  - `src-tauri/src/maintenance.rs`：`IndexHealth` + `assess_index_health()`；阈值 `VACUUM_FREE_BYTES = 64 MiB`、`HEALTH_MIN_FILES = 500`、`REBUILD_BYTES_PER_FILE = 512 KiB`，返回 `ok | vacuum | rebuild` 和一句带数字的建议。
  - `src-tauri/src/indexer/mod.rs`、`src-tauri/src/agent/mod.rs`、`src-tauri/src/agent/mcp.rs`：`index_state` 新增 `tantivy_bytes`、`metadata_bytes`、`metadata_free_bytes`、`index_bytes_per_file`、`health`、`health_advice` 六个字段（daemon `/state`、CLI `state --json`、MCP `index_state` 三处一致）。
- **验证**：冒烟里 `index_state` 返回 `health=ok` 与 `health_advice`；改前样本不含这六个字段。
- **回滚**：同 LC-08。

## LC-12 构建修复：CLI 二进制嵌入 Common Controls v6 manifest（0xC0000139 真因之一）

- **现象**：新 `kensaku-cli.exe` 一起动就 `0xC0000139 STATUS_ENTRYPOINT_NOT_FOUND`；旧版 `--help` 能过。`dumpbin /imports` 对比发现新版引入了 `user32/gdi32/dwmapi/comctl32`（旧 cli 是纯控制台），`TaskDialogIndirect` 只在 comctl32 v6 里有，而 `kensaku-cli` 这个独立 crate 的 exe 没有 manifest（`embed_resource::compile_for_everything` 只在 `src-tauri` crate 内广播，资源不跨 crate 传递），于是加载到 System32 的 comctl32 v5 直接失败。
- **修复**：新增 `cli/build.rs`（对 `src-tauri/app.manifest.rc` 调 `embed_resource::compile_for_everything(...).manifest_required()`）与 `cli/Cargo.toml` 的 `[build-dependencies] embed-resource = "3"`。
- **验证**：重编后 `kensaku-cli.exe --help` 退出码 0；`dumpbin /dependents` 仍无 onnxruntime 依赖。
- **回滚**：`git revert <构建修复提交>`。

## LC-13 阅读账本版本号默认值修复

- **现象**：冒烟 `mcp.reading_ledger_roundtrip` 断言 `version == 1` 失败，实际落盘 `"version":0`。
- **原因**：`agent/ledger.rs::load()` 文件不存在时返回 `LedgerFile::default()`（derive 出来的 `version: 0`），随后的 `save()` 把 0 写回文件。
- **修复**：手写 `impl Default for LedgerFile` 写入 `LEDGER_VERSION`（1）。
- **验证**：冒烟重跑 `mcp.reading_ledger_roundtrip` 通过（`version:1`）。
- **回滚**：`git revert <同一提交或单独提交>`。

---

## 不做的事（明确记录，避免以后重复讨论）

| 方案 | 为什么不做 |
| --- | --- |
| 索引侧简繁折叠 | 实测 CJK 索引膨胀 9.73×（`docs/BENCHMARKS.md:223`），收益不抵体积 |
| 拼音写进 `FileEntry` | 会让每个条目变宽、索引变大；懒加载附加表已经够快，索引变了自动重建 |
| 改 `finalize_score` 权重来「顺带」输出证据 | 会动排序语义；证据字段一律只读附带 |
| 名字倒排 / trigram 大改 | 属于索引大结构改造，违反本次「小改动栈」口径 |
| 账本塞进搜索/索引模块 | 账本是 AI 侧状态，与检索无关，独立模块 + 只挂 MCP 工具 |