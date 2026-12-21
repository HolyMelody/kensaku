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

- **提交**：`361a04fdd6d97f48e9ed456af2568d32faed43f3`（`361a04f`，WP6–WP9 + CLI manifest + 账本默认值合并提交）
- **目的**：默认不要整盘扫，也不要把索引默认堆在快满的系统盘；首次启动时按磁盘余量把数据目录引到空间更大的盘。
- **文件**：
  - `src-tauri/src/util/disk.rs`（新增）：`free_bytes`（Windows `GetDiskFreeSpaceExW`/`A`，unix `statvfs`）、`candidate_volumes`、`MIN_SYSTEM_FREE_BYTES = 10 GiB`、纯函数 `preferred_data_dir`，含 5 个单测。
  - `src-tauri/src/util/mod.rs`：注册 `disk`。
  - `src-tauri/src/config.rs`：默认排除表补 Windows/Program Files/ProgramData/`$Recycle.Bin`/System Volume Information/Recovery/PerfLogs/WinSxS/Installer/Package Cache/CrashDumps/INetCache/Temporary Internet Files 与 `.nuget/.conda/.terraform/.angular/.parcel-cache/.dart_tool`；`config_dir()` 在「首次新建且系统盘可用 < 10 GiB」时改用 `<最大非系统卷>\KensakuData`，已有数据目录不动只 `warn_if_data_drive_is_tight`（< 2 GiB 告警）；`CURRENT_CONFIG_VERSION` 8 → 9，并有 v9 一次性迁移。
- **验证**：`cargo test --lib util::disk` 5 条全绿；`kensaku-cli state --json` 的 `index_bytes` 等字段。
- **回滚**：`git revert 361a04f`。

## LC-09 资源档位（WP7）

- **提交**：`361a04f`（同上）
- **目的**：16 GB 常驻机器上默认低占用。
- **文件**：
  - `src-tauri/src/util/budget.rs`：`DEFAULT_DECODE_BUDGET_BYTES` 768 → 512 MiB（对应测试改名 `decode_budget_is_512_mibibytes`）。
  - `src-tauri/src/indexer/extract/mod.rs`：`extraction_concurrency_for(c) = c.saturating_sub(2).clamp(2,4)`；ZIP magic 但扩展名未知时由 `Docx` 改判 `Unknown`（压缩包不再被当文档解析）。
  - `src-tauri/src/config.rs`：`semantic_enabled` 默认 `false`；新增 `pause_indexing_on_battery`（默认 `true`）；`content_max_file_size_mb` 默认 100 → 50。
  - `src-tauri/src/indexer/mod.rs`：`pace_on_battery` 增加 cancel 参数，电池时真正暂停（2 s 切片轮询）。
- **回滚**：同 LC-08。

## LC-10 AI 入口适配（WP8）

- **提交**：`361a04f`（同上）
- **文件**：
  - `src-tauri/src/config.rs`：新增 `agent_scoped_roots`（默认 home），v9 迁移为空 scope 补 home。
  - `src-tauri/src/cli.rs`：新增 `kensaku-cli index [--json] [--timeout SECONDS]`——无窗口、无 daemon 的一次性索引子命令（`IndexerManager::new(config)` + `state_json()`；完成判定 `is_indexing=false`、非提取中且 `content_indexed` 连续两次不变；默认 1800 s 超时）；USAGE 同步。
- **回滚**：同 LC-08。

## LC-11 体积健康检查（WP9）

- **提交**：`361a04f`（同上）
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
- **提交**：`361a04f`（同上：`cli/build.rs` + `cli/Cargo.toml` 的 `[build-dependencies] embed-resource`）
- **回滚**：`git revert 361a04f`。

## LC-13 阅读账本版本号默认值修复

- **现象**：冒烟 `mcp.reading_ledger_roundtrip` 断言 `version == 1` 失败，实际落盘 `"version":0`。
- **原因**：`agent/ledger.rs::load()` 文件不存在时返回 `LedgerFile::default()`（derive 出来的 `version: 0`），随后的 `save()` 把 0 写回文件。
- **修复**：手写 `impl Default for LedgerFile` 写入 `LEDGER_VERSION`（1）。
- **验证**：冒烟重跑 `mcp.reading_ledger_roundtrip` 通过（`version:1`）。
- **提交**：`361a04f`（同上：`src-tauri/src/agent/ledger.rs` 的 `impl Default for LedgerFile`）
- **回滚**：`git revert 361a04f`。

## LC-14 数据目录导向修复（WP6 回归）——提交 `5bcd9de`

- **现象**：单元测试日志出现 `[Kensaku] system drive is short on space; placing data in C:\KensakuData instead of C:\Users\public\AppData\Roaming\kensaku`，而此时 C: 实际剩 68.7 GB、D: 52.2 GB、E: 44.5 GB。
- **三个原因**：
  1. `config_dir()` 对「尚未创建」的新目录调 `free_bytes`，`GetDiskFreeSpaceExW` 对不存在路径失败返回 `None`，被 `preferred_data_dir` 当作「空间不足」；
  2. `preferred_data_dir` 用 `platform_default.components().next()` 取系统卷，得到的是 `C:`（Prefix）而不是候选卷里的 `C:\`，比较永不相等 ⇒ 系统盘未被排除，还因余量最大被选中；
  3. 单测 `an_unknown_system_free_value_does_not_move_anything` 名字说「不移动」，断言却是 `Some(D:\)`，与函数文档（unknown ⇒ 回退平台默认）相反。
- **修复**：`util/disk.rs` 新增 `free_bytes_near`（向上找最近的已存在祖先再探测）与 `volume_root_of`（Windows 把 `C:` 还原成 `C:\`），过滤条件改 `!root.starts_with(&system_root)`；`platform_free == None` 直接返回 `None`；`config.rs::config_dir()` 改用 `free_bytes_near`。单测：断言改 `None`，新增 `the_system_volume_is_never_chosen_even_when_it_is_the_roomiest`、`free_bytes_near_resolves_a_directory_that_does_not_exist_yet`（util::disk 5 → 7 条）。
- **验证**：`cargo test --no-default-features --lib util::disk` → 7 passed, 0 failed。
- **回滚**：`git revert 5bcd9de`。

## LC-15 预算等待单测去时序化——提交 `5bcd9de`

- **现象**：`util::budget::tests::a_waiter_proceeds_once_space_is_released` 在满载机器上失败 `waiter did not block`（`budget.rs:262`）。
- **原因**：测试用「主线程 sleep 30 ms 后 drop，再断言 waiter 的等待 ≥ 20 ms」，waiter 线程若在 30 ms 内没被调度到 `acquire`，等待时间≈0，断言假失败；实现本身没有锁竞争问题。
- **修复**：改为 mpsc 握手——waiter 先发「即将 acquire」，主线程收信后 sleep 50 ms 断言「还没拿到许可」（`try_recv` 为空），drop 后要求 5 s 内收到许可。不再依赖线程调度时序。
- **验证**：`cargo test --no-default-features --lib util::budget::tests::a_waiter_proceeds_once_space_is_released -- --exact` 通过。
- **回滚**：`git revert 5bcd9de`。

## LC-16 config 默认值断言随 v9 更新——提交 `5bcd9de`

- `v6_moves_old_defaults_and_keeps_user_choices`、`fresh_defaults_are_the_1_0_10_defaults` 里 `content_max_file_size_mb` 断言 100 → 50（v9 资源档位新默认）；`v8_migration_turns_auto_updates_off_for_old_configs` 断言 `config_version == 8` → `CURRENT_CONFIG_VERSION`（现在 9）。`config::tests::` 28 passed。
- **回滚**：`git revert 5bcd9de`。

## LC-17 `get_stats` 健康字段与 UI（HIG 打磨）——提交 `62cd150`

- **`src-tauri/src/commands.rs`**：`stats_for()` 的 `index` 对象新增 `metadata_free_bytes`、`health`、`health_advice`（调用 `maintenance::assess_index_health`），让桌面端设置页能显示与 `kensaku-cli state --json` / MCP `index_state` 同一套健康结论。
- **前端**（`src/App.tsx`、`src/App.css`、`src/types.ts`、`src/components/*`、三语 `locales/*`、`docs/DESIGN-UI.md`）：
  - `Ctrl/Cmd+K` 聚焦搜索框；`↑↓ / Enter / Esc` 既有行为经核对未改。
  - WCAG AA 对比度 token：浅色 `--fg-subtle` `#a1a1a6`→`#6c6c71`（2.49→5.05:1），深色 `--fg-subtle` `#636366`→`#838388`（3.29→5.22:1），浅色 `--success` `#248a3d`→`#1f7a36`（4.25→5.22:1），均由 `design/apple-design-skill/scripts/contrast.mjs` 实算。
  - 搜索错误面板（警告图标 + 文案 + 重试按钮，重试递增 nonce 重新检索），不再只 `console.error`。
  - `role="dialog"` / `aria-modal` / `aria-label`（HelpDialog、DuplicatesModal、SetupModal）、图标按钮 `aria-label`、`/` `@` 弹层 `listbox/option/aria-selected`、toast `role=status aria-live=polite`。
  - 设置页统计区：`health` 字段存在时渲染 `ok | vacuum | rebuild` 状态行，优先显示后端 `health_advice`。
  - 三语（zh/en/ru）同步新增 `errors.searchFailed`、`help.keys.focusSearch`、`settings.health.{vacuum,rebuild}`；未改 i18n key 结构、未加依赖。
- **验证**：`contrast.mjs` 实测（见 `kensaku-notes/ui-review.md`）；`npx tsc --noEmit` / `npx vitest run` NOT RUN（仓库无 `node_modules`，按约束不装依赖）。
- **回滚**：`git revert 62cd150`。

## LC-18 watcher 启动空窗修复——提交 `8bdcdcb`

- **提交**：`8bdcdcb` `sampan: reconcile once after watcher registration to close the crawl-to-watch gap`
- **现象**：`smoke_kensaku.py` 的 realtime 检查轮换失败：11:22 构建 `realtime.modify_content` 90 s 超时；16:30 构建 `realtime.add_content` / `realtime.add_pinyin` 90 s 超时，而 `modify`/`delete` 同一轮正常。
- **原因**：`indexer/mod.rs:1708` 在**初始 crawl 全部完成之后**才 `start_file_watcher`。crawl 走完目录到 watcher 注册完成之间存在一段空窗：期间创建/修改的文件既不进 crawl 的结果，也不会产生任何事件，永久漏索引。16:30 轮 `daemon-run2.log` 证实 crawl 只扫到 9 个文件（没有 `新增-实时文件.txt`），随后才打印 `Watching ...`——create 事件已丢失。
- **修复**：`src-tauri/src/indexer/watcher.rs` 在 `watcher_ok.store(registered > 0)` 之后立刻 `spawn_rescan(...)` 跑一次 `rescan_watched_dirs`（只对 metadata 有差异的路径 `handle_file_upsert`，未变化条目只读目录列表；顺带清理空窗期被删的文件）。
- **冒烟脚本**：`smoke_kensaku.py` 的 realtime 阶段改为 `wait_watching(dlog, 180)` 等 daemon 日志出现 `Watching ` 再写文件（原来固定 `sleep(4.0)`）。
- **验证**：16:47 构建重跑 `smoke_kensaku.py`（`smoke-stdout-5.txt`），18/18 passed、`SMOKE_EXIT=0`；watcher 注册 5.3 s；realtime 四路：add 2.3 s / pinyin 0.4 s / modify 4.8 s / delete 0.5 s。
- **回滚**：`git revert 8bdcdcb`。

## LC-19 测试层修复——提交 `0664287`

- **提交**：`0664287`（`06642872f1e2e29754bad0eeb3597a0f38a407cf`）`sampan: LC-19 test fixes (semantic tests install enabled registry, extract concurrency expectations, index_state active_model_id, hang-guard bound)`
- **目的**：全量 lib 收口前修复 6 条失败用例——语义测试未安装开启的 static registry、CPU 容量断言与 `clamp(2,4)` 不符、4 条 extract「不挂死」阈值在大进程里超时、`active_model_id` 断言口径错误。
- **文件**：
  - `src-tauri/src/embed/model.rs`：新增 `#[cfg(test)] ModelRegistry::install_for_test`，供语义测试安装开启的 static registry。
  - `src-tauri/src/search/mod.rs`：两个语义测试（`semantic_floor_drops_weak_semantic_only_hits`、`semantic_search_respects_semantic_enabled_and_model_id`）改用开启的 static registry 并调用 `install_for_test`。
  - `src-tauri/src/indexer/extract/mod.rs`：`extraction_reserves_cpu_capacity_without_starving_small_machines` 断言随 `clamp(2,4)` 更新；4 条「不挂死」extract 测试阈值 2 s → 15 s（`extract_document` 每次 `release_memory` / `EmptyWorkingSet`，大进程里秒级返回）。
  - `src-tauri/src/agent/mcp.rs`：`index_state_tool_reports_counts` 的 `active_model_id` 断言改为等于 registry 的 `model_id`（WP7 默认 semantic 关时为 0）。
- **验证**：`ser4-semantic.log` 8 passed / 0 failed；全量 lib `full-test-final3.log`：631 项，623 passed / 0 failed / 8 ignored，exit=0。
- **回滚**：`git revert 0664287`。

## LC-20 收尾：模态可访问性、设置页性能卡、登录不抢焦点、ocr 死代码门控——提交 `ba516f8`

- **提交**：`ba516f8`（`ba516f80f849fa0dbd245381d7f21943cb56a9af`）`sampan: LC-20 close-out (modal a11y, settings performance card, tray-only sign-in launch, ocr dead_code gating)`
- **前端可访问性**：
  - `src/components/PreviewDialog.tsx`、`DetailsDialog.tsx` 的 `role="dialog"` 补 `aria-modal="true"`（此前只见于 Help/Duplicates/Settings/Setup）。
  - `SetupModal.tsx` 的 `Shell` 新增必填 `label` prop → `aria-label`：就绪态 `t("done.title")`、索引进度态 `t("indexingMark")`、三步向导按 `folders.title` / `ocr.title` / `mode.title`。
  - `src/types.ts`：`IndexStats` 补 `metadata_free_bytes?: number`（`commands.rs` 的 `stats_for` 已有该字段，前端此前未声明）；`KensakuConfig` 补 `name_search_threads?: number`；`RuntimeStats` 补 `decode_budget_bytes?: number`（`emptyStats()` 同步）。
- **设置页「性能与内存」卡**（`SettingsModal.tsx` 通用页新增 `performance` Card）：
  - 名字检索线程数：`Stepper` 1–8，值 `config.name_search_threads`（缺省按后端默认 `(cores/2).clamp(4,8)` 显示），保存后 `commands.rs` 的 `save_config` 立即 `set_name_search_threads(clamp(1,8))`；
  - 解码内存预算：只读展示 `get_stats().runtime.decode_budget_bytes`（`commands.rs` runtime 对象新增 `"decode_budget_bytes": crate::util::budget::decode_budget().total()`，默认 512 MiB，由环境变量 `KENSAKU_DECODE_BUDGET_MB` 覆盖、重启生效，说明文案写明）；
  - 三语 `src/locales/{zh,en,ru}/settings.json` 新增 `performance.{title,nameSearchThreads,nameSearchThreadsDescription,decodeBudget,decodeBudgetDescription,decodeBudgetUnknown}`。
- **登录自启不抢焦点**（Rust 侧）：
  - 改前：`tauri.conf.json` 的 `windows` 为空，窗口由 `main_window::create()` 以 `.visible(false)` 建出，`present()` 统一 `show() + unminimize() + set_focus()`；`lib.rs` 的 `open_window_on_start = !is_setup || config.app_mode == "app"`。app 模式下开机自启登录时会 `show()+set_focus()` 抢前台焦点。
  - 改后：`commands.rs::autostart_handle()` 注册项带 `--autostart` 参数；`lib.rs` 计算 `launched_at_login = args.contains("--autostart")`，`open_window_on_start = !is_setup || (app_mode == "app" && !launched_at_login)`——登录自启只驻留托盘，点托盘 / 快捷键才置前；新增 `commands::refresh_autostart_args()`（release 且已启用时重写一次 Run 项，让旧的无参注册也带上 `--autostart`；`auto-launch::is_enabled` 只查值是否存在，旧项不会误判为关闭）。
  - 交互路径不变：快捷键 / 托盘 / 二次启动 `show()` 仍 `set_focus()`。
- **ocr.rs 4 条 dead_code warning**：`runtime_file_name` / `runtime_candidates` 加 `#[cfg(any(feature = "accurate-ocr", test))]`（生产用仅在 `runtime_probe` 的 accurate-ocr 分支，测试 `runtime_is_looked_up_where_each_installer_puts_it` 仍覆盖）；`SELF_TEST_IMAGE` / `SELF_TEST_EXPECTED` 加 `#[cfg(feature = "accurate-ocr")]` 并保留 `pub(crate)`（`ocr_indra::self_test` 在该 feature 下引用）。`kensaku-daemon` bin 的 `socket_path` never used 属上游既有、仅 unix 用，未动。
- **验证**：`cargo check --tests --no-default-features` EXIT=0，lib 0 warning（`logs2/check-tests2.log`）；全量 lib `logs2/full-test-final4.log`；`tsc --noEmit` EXIT=0（`logs2/tsc3.exit`）；`vitest run --maxWorkers=2` 13 files / 72 tests passed EXIT=0（`logs2/vitest4.log`，依赖 `bun install --frozen-lockfile` 109 包，`node_modules/` 已在 `.gitignore` 未入库）；重编 `EXIT=0 5m26s`。
- **回滚**：`git revert ba516f8`。

## LC-21 第三轮收尾：焦点环对比度、daemon 警告清零、启动/自启单测、默认 feature 全量测试——提交 `92b5618`

- **提交**：`92b5618`（`92b5618b9fb5b32b63da0da9007b59c58095b4bf`）`sampan: LC-21 close-out (focus ring uses full --blue for 3:1, daemon socket_path cfg(unix), startup-window + autostart Run-key tests, a11y/settings jsdom test)`
- **焦点环对比度（`src/App.css`）**：`:focus-visible` 的外框由 `color-mix(in srgb, var(--blue) 70%, transparent)` 改为 `2px solid var(--blue)`。实测（`contrast.mjs` 的 `parseColor/composite/contrastRatio`）70% 混色在浅色 `--bg`/`--panel`/`--bg-sunken` 上为 2.84/2.90/2.76:1、深色 `--panel` 上 2.91:1，低于非文本 3:1；100% 实色后浅色 4.54/4.70/4.31/4.12:1、深色 5.39/4.66/4.95/3.95:1 全部 ≥3:1。`--blue` 值不变（浅 `#0071e3` / 深 `#0a84ff`）；`SearchBar` 光标 4.54 / 5.39:1、`SetupModal` 完成页 `text-blue` 说明文字落在 `.surface`（`--panel`）上 4.70 / 4.66:1（≥4.5）、`WindowModePicker` 装饰蓝在 `--accent-soft` 合成底上 ≥3.95:1。终判见 `kensaku-notes/ui-review-verify.md` 「LC-21 追加核验」。
- **`kensaku-daemon` bin 的 `socket_path` never used 警告（`cli/src/bin/kensaku-daemon.rs`）**：`socket_path`（`$XDG_RUNTIME_DIR/kensaku.sock`）加 `#[cfg(unix)]` 与文档注释（Windows 走命名管道名 `kensaku`，见 `socket_name`）；不改变任何平台行为。`cargo check --manifest-path cli/Cargo.toml --bins` 0 warning（`kensaku-notes/logs2/lc21-check-cli.log`）。
- **启动不抢焦点的可测化（`src-tauri/src/lib.rs`）**：把 `open_window_on_start = !is_setup || (app_mode == "app" && !launched_at_login)` 提取为 `fn should_open_window_on_start(is_setup, app_mode, launched_at_login) -> bool`（调用处不变），在 `reset_tests` 加两条单测 `app_mode_opens_its_window_unless_launched_at_login`、`launcher_mode_starts_in_the_tray_but_pending_setup_always_opens`。
- **自启参数注册表探针（`src-tauri/src/commands.rs` `mod tests`）**：新增 `#[cfg(windows)]` 测试 `autostart_run_value_carries_the_flag_and_disable_removes_it`——以一次性值名 `KensakuAutostartProbe<pid>` 按 `autostart_handle` 相同选项（`AutoLaunchBuilder` + `WindowsEnableMode::CurrentUser` + `set_args(&["--autostart"])`）enable → `reg query HKCU\...\Run /v <name>` 断言含 `--autostart` → disable → 断言 `is_enabled()==false` 且 `reg query` 失败（清理探针值，不碰真实 `Kensaku` 项）。
- **前端 a11y / 设置页性能卡的组件级渲染测试（新增 `src/components/CloseoutA11y.test.tsx`，4 tests）**：jsdom + `createRoot` 断言 `PreviewDialog` / `DetailsDialog` / `SetupModal` 的 `role="dialog"`、`aria-modal="true"`、`aria-label`（`preview.title` / `title` / `folders.title`）；`Settings` 通用页「性能与内存」卡：标题、线程 `Stepper` 默认 4、`+` 按钮 `aria-label="stepper.increase"` 点击后变 5、保存按钮由 `disabled` 变可点、`save_config` 入参 `config.name_search_threads === 5`；解码预算读 `get_stats().runtime.decode_budget_bytes`（536870912 → 显示 `512 MB`）。
- **验证**：默认 feature（`accurate-ocr` 开）全量 lib 单测 `logs2/full-test-default.log`：`627 passed; 0 failed; 14 ignored`，`EXIT=0 elapsed=52m42s`（含上文 3 条新 Rust 单测 `ok`；14 条 ignored 全部为需真实 OCR/embedding 模型目录或人工计时的手动用例，属环境/门槛，不是失败）；`--no-default-features` 的 `cargo check --tests` 0 warning（`logs2/lc21-check-nodefault.log`）；cli 两个 bin 的 `cargo check --bins` 0 warning；`tsc --noEmit` EXIT=0（`logs2/tsc-lc21.log`）；`vitest run --maxWorkers=2` 14 files / 76 tests passed EXIT=0（`logs2/vitest-lc21b.log`）；重编 `logs2/msvc-rebuild.log`：`EXIT=0 elapsed=5m48s`，0 warning；`smoke_kensaku.py` 18/18 passed `SMOKE_EXIT=0`（`logs2/smoke-lc21.txt`）；新二进制 `kensaku-cli.exe` 66,818,048 B `8BB574DFE2920B93CD6398F0BEE6B7705DA6776673AFEA39CA3181E3C0EE433B`、`kensaku-daemon.exe` 66,312,192 B `5B08C5A65232D0A1CAA1D9F692C6258777C8FC714788CAA8638C4858CA72A3B3`。
- **未做（NOT RUN）**：GUI 窗口级实测（无已构建的 Tauri GUI 可执行文件；`agent-desktop list-windows` 已确认无 Kensaku 窗口），由 jsdom 渲染测试 + Windows 注册表探针单测 + 静态核对替代。
- **回滚**：`git revert 92b5618`。

## LC-22 用户实机 GUI 搜索「m」无结果的排障（无代码改动）

- **提交**：无（纯数据/操作修复；仓库工作区无改动，`kensaku-cli.exe` / `kensaku-daemon.exe` / GUI 均未重编，SHA 同 LC-21 与 R7）。
- **现象**：用户截图——Kensaku 窗口搜索「m」→「还没有名为m的结果」，左下角 `0 个文件`，橙色 `3 个问题`。
- **根因**（完整证据与命令输出见 `kensaku-notes/TRACE-empty-search.md`）：桌面上的窗口是 R7 窗口级实测用的 debug GUI 实例（`kensaku-build\target-msvc\debug\kensaku.exe`，00:30:15 构建，`E8EDBC14…DB109`），启动时被 `KENSAKU_DATA_DIR` 指到 `kensaku-notes\gui-test\data`——只监视 `gui-test\corpus` 的 4 个测试 txt（名字与内容都不含 `m`，也没有 pdf），且 R7 把夹具配置的 `is_setup_complete` 强写为 `true`（跳过首次设置向导）。本机从未有过真实用户库：`%APPDATA%\kensaku` 不存在、各盘根无 `KensakuData`、`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 无 Kensaku 项。搜索链路无缺陷：CLI 同目录 `m`/`type:pdf`/`*` 均 0、`alpha`→1/`notes`→1/`会议`→1/`报告`→2；GUI 输入 `alpha`→`1 条结果`（notes.txt）；同版 CLI 对 bench 真语料 `data-code-after-real`（431 文件）`m`→55 条。`run_doctor` 15 项检查：13 正常 + 2 警告（`Model files` 缺 `model.safetensors/tokenizer.json/config.json` 3/3；`Accurate PP-OCR pack` 缺 3/3），都不阻塞关键词/文件名检索（语义、OCR 都关）。截图时的「3 个问题」= 同两条 + 挂载瞬间一条瞬态；重启后为 `2 个健康问题`。
- **修复（数据层，均在 `E:\My_New\Sampan-Pro` 内）**：停掉夹具实例；新建 `kensaku-notes\user-data\config.json`（以 HEAD 默认 65 项 `excluded_dirs`、v9 为底，`watched_dirs=["E:\\考研","D:\\Book","D:\\Magzine"]`，`is_setup_complete=true`、`first_scan_done=false`、`app_mode="app"`、`language="zh"`、`theme="light"`、`semantic_enabled=false`、`ocr_enabled=false`、`auto_update=false`、`agent_scoped_roots=[]`）；用 `KENSAKU_DATA_DIR=…\user-data` 启动 GUI（pid 14264，01:28:49），界面显示「索引中 / 正在校验文件」。crawl 启动后（~80k 文件、~56 GB）截至 01:41 仍在 Phase 1 walking（`state --json`: files=0，`metadata.db-wal` 189,552 B），**`user-data` 上的 `search m` 尚未出结果，待 crawl 完成后复验**（`state --json`、`search m --json`，见 TRACE §8）。
- **未做**：未改任何 `src/` / `src-tauri/` 代码，未新增单测、未重编；`gui-test\data` 夹具目录保留为证据、不再用于启动；未写 `%APPDATA%\kensaku`、未改注册表。
- **回滚**：删除 `kensaku-notes\user-data\` 即可（无代码/提交可回滚）。若要回到 R7 的窗口实测状态，以 `KENSAKU_DATA_DIR=…\gui-test\data` 重启 GUI。

## LC-23 user-data 实机验收：walk 慢修、进度可见性、健康规则、夹具清理（提交 `sampan: LC-23 …`）

- **改动文件**（`src-tauri/src/`）：`indexer/walker.rs`（`PathFacts` / `path_facts`：`std::fs::metadata` → `GetFileAttributesExW`，Windows 下 walk 由分钟级降到 9.5–20.5 s；`walk_directories_with_progress` 进度回调）、`indexer/mod.rs`（crawl 时间线写 crashlog：walk/metadata/extraction/finished；per 500 条进度）、`maintenance.rs`（`assess_index_health` 增 `deleted_docs` 入参：`per_file > 512 KiB` 且 `deleted_docs > 0` 才报 `rebuild`）、`commands.rs`、`agent/mod.rs`（调用方适配）、`src/components/IndexingBanner.tsx`（walk 进度显示）。
- **不改**：路由/打分语义、schema、前端其它组件。
- **Why**：user-data 上 crawl 的 walk 阶段耗时异常（`std::fs::metadata` 在 Windows 走 `CreateFileW`，被 on-access filter 拖到 15–17 ms/文件）；`state --json` 的 `health="rebuild"` 仅凭 per-file 均值报警，没有看是否真有 deleted docs。
- **验证**：`logs2\full-test-default.log` 633 passed / 0 failed / 14 ignored；实机 crawl 121.0 s（walk 20.5 s / metadata 0.7 s / extraction 98.8 s）；右键菜单 → 预览/详情对话框快照（`gui-test\snap-ud2-previewdialog.json` / `snap-ud2-detailsdialog.json`）；`--autostart` 实测：主窗口不创建（仅 debug 控制台窗），`HKCU\…\Run` 无 Kensaku 项。
- **夹具清理**：`gui-test\data` → `gui-test\fixture-data-archived-20261218`；删 `kensaku-notes\probe-timing\`、`kensaku-notes\tmp_schema.py`。
- **回滚**：`git revert <LC-23 commit>`。

## LC-24-A 索引 13 GB 膨胀：死段 GC + 孤儿段清扫（提交 `sampan: LC-24 …`）

- **改动文件**：`src-tauri/src/indexer/content.rs`（`ContentIndex::garbage_collect()`；`ContentIndex::sweep_orphan_segments()`；`index_dir` 字段；`new()` 末尾依次调用两者并写 `kensaku.log`：`index gc at open: managed deleted X, failed Y; orphan segments deleted A, failed B`；新增单测 `orphan_segment_files_are_swept_at_open`）、`src-tauri/src/indexer/mod.rs`（crawl finished 后对 content index 调 `garbage_collect()`，写 `scan: index gc — deleted …`）。新增诊断示例 `src-tauri/examples/index_stats.rs`（`cargo run --example index_stats` 打印 docs / content_raw 分布；日志 `logs2\index-stats.log`）。
- **根因**：不是数据膨胀。活索引 5 段 2.53 GB（`content_raw` 1619 MiB / 20590 doc，p50 4 KiB）正常；13 GB 中有 10.7 GB 是**删不掉的死段**：① 合并后旧段被本进程 reader 的 mmap 持有，Windows `fs::remove_file` 失败，tantivy 只在下次 commit 重试 → crawl 一结束就永远留在盘上；② `run_rebuild` 的 `remove_dir_all(index_dir)` 在 Windows 删得掉 `meta.json`/`.managed.json` 却删不掉 mmap 中的段文件，随后 `ContentIndex::new` 走 `Index::create_in_dir` 新建 `.managed.json` → 旧段脱离 managed，tantivy GC 永不回收（02:06–02:35 的 11 组段即反复 rebuild 的残留）。
- **关键点**：孤儿清扫用 `SegmentId::uuid_string()`（32 hex）比对文件名，不能用 `short_uuid_string()`（仅 8 位，会误删活段——单测抓到过）。
- **验证**：user-data 重启（10:28:45，`kensaku.exe` 10:27:12 / `5F07F3EE…C750`）：`index gc at open: managed deleted 0, failed 0; orphan segments deleted 46, failed 0`，index 13.66 GB → 2.47 GB；`state --json`：`health="ok"`、`index_bytes=2,660,606,187`、`index_bytes_per_file=113,925`、`health_advice="2537 MiB index for 23354 files (110 KiB/file)"`。
- **回滚**：`git revert <LC-24 commit>`；数据层无需回滚（GB 级死文件已被删）。

## LC-24-B `search mz` 排序噪声：fuzzy 紧凑度闸门 + 拼音命中优先（同一提交）

- **改动文件**：`src-tauri/src/search/fuzzy.rs`（`allowed_slack(n) = (n/4).max(1)`、`indices_are_tight`、`tight_match`；`score_entry` 增 `indices: &mut Vec<u32>`；新测试 `scattered_subsequence_letters_are_not_a_fuzzy_match`、`near_typo_still_matches_a_dropped_or_repeated_letter`）、`src-tauri/src/search/pinyin.rs`（`search_pinyin` 质量排序 class 0/1/2 → key 长度 → id；新测试 `shorter_initials_key_ranks_first`；`table_is_rebuilt_when_generation_changes` 期望更新）、`src-tauri/src/search/mod.rs`（name tier 先 pinyin 后 fuzzy；RRF 权重 `_ if pinyin_hits > 0 => (1.3, 0.8, 0.8, 0.5)`；新测试 `pinyin_initials_outrank_content_only_and_loose_fuzzy_hits`）。
- **Why**：`mz` 在 user-data 上头部是内容层命中的 PDF（601658_2021.pdf score 0.997）与无阈值子序列 fuzzy 名（p83-menu-zoom.png、Magzine…），拼音首字母命中（民主.md 等）排到 #441–#472（0.158）。
- **验证**（user-data，`kensaku-cli.exe` 10:34:50 / `6198B47A…58A0`，limit 100）：`total 473 → 226`；top20 全为 FileName 命中（名著.md 0.988、民主.md #2 0.972、民族.md、美洲.md、明治维新.md、毛泽东思想万岁.pdf…）；无关 PDF 首个 #38（601658_2021.pdf 0.612）；GUI 复测 `gui-test\shot-lc24-gui-mz.png`。对照表与命令见 `kensaku-notes\TRACE-empty-search.md` §13。
- **回滚**：同 LC-24 提交（`git revert`）。

## LC-24-C 索引常驻增长续修：合并策略分层 + 每次 commit 后 GC + 限龄孤儿清扫（提交 `576768d`）

- **改动文件**：`src-tauri/src/indexer/content.rs`（`open_content_writer` 调 `LogMergePolicy::set_min_layer_size(1_000)`，常量 `CONTENT_MERGE_MIN_LAYER_SIZE`；`commit()` 在 `writer.commit()` 后排队一次 `garbage_collect_files()`，并在 `reader.reload()` 后调 `sweep_orphan_segments_older_than(ORPHAN_SWEEP_MIN_AGE)`；`ORPHAN_SWEEP_MIN_AGE = 300 s`；`sweep_orphan_segments()` 改为零龄版本，新增 `sweep_orphan_segments_older_than()`：跳过活段、跳过 `.managed.json` 里注册过的文件、按 mtime 过龄才删；新单测 `orphan_sweep_with_grace_keeps_young_files_and_managed_segments`）、`src-tauri/src/indexer/mod.rs`（crawl 结束：`garbage_collect()` + `sweep_orphan_segments_older_than(ORPHAN_SWEEP_MIN_AGE)`，日志 `scan: index gc — deleted … still mapped; swept … orphan file(s), … failed`）。
- **Why（10:30–10:47 实测）**：10:28 首次 GC 后索引 2.47 GB，但 GUI 常驻 15 分钟又涨到 4.62 GB（10:45:31，109 文件）。两条叠加：① tantivy 默认 `LogMergePolicy` 的 `min_layer_size=10 000` 把「小于 1 万 doc」全部并进同一层：16 939-doc 大段之下，3 700-doc 的中段（~520 MB）和陈旧的 1-doc watcher 提交同层，**每 7 次 1-doc 提交就把 3 700-doc 段整段重写一次**（10:25 / 10:32 / 10:35 / 10:38 / 10:40 / 10:45 各出现一个 ~518 MB 新段）；② 旧副本的删除只在下次 commit 的 GC 或进程启动/ crawl 结束才做，常驻期间只增不减（`index-lc24b-at-stop.txt`：289dd308 + c656f5cc 活段 2.53 GB，4 个 518 MB 段 + 1 个 189 MB 半段为死段 2.26 GB）。
- **关键点**：`fs::remove_file` 在本机 Rust 1.100.1 上对**仍被 mmap 的文件**返回 `Ok` 且名字立即消失（探针 `kensaku-notes\probe\mmap_probe.rs` / `gc_probe.rs`），所以删不掉不是 mmap 造成的，而是 GC 调用时机的缺口；孤儿清扫必须跳过 `managed`（合并中的输出先注册再写盘），并设 300 s 龄限防误删；`atomic_write` 可注册「已注册但未进 meta」的段文件（单测用）。
- **验证**：`logs2\full-test-default.log` 634 passed / 0 failed / 14 ignored（新增 1 条）；`content-orphan-tests.log` 2 passed。user-data 重启（10:55:15，`kensaku.exe` 10:53:21 / `F500BA54…1B74`）：`index gc at open: … orphan segments deleted 13, failed 0`，4.678 GB → 2.469 GB；之后 5 分钟每 30 s 采样（`logs2\lc24d-growth.txt`）：恒 2.47 GB，orphanIds=0，live 段 289dd308(1937 MB)+c656f5cc(591 MB)+4 个 ≤1 MB 小段，小段随提交分分合合、总大小不变；`state --json`（`logs2\state-lc24d-after.json`）：`files=23391`、`content_docs=20647`、`index_bytes=2,664,280,052`、`index_bytes_per_file=113,901`、`health="ok"`；`search mz`（`logs2\search-mz-after-d.json`）：`total=226`，top20 全 FileName、民主.md #2（0.971）。
- **回滚**：`git revert 576768d`。

## LC-25 收尾五项：拼错容错、对话框焦点、PDF 早停与 skip 原因、release 构建（提交 `29e7dd8`）

**触发**：LC-24 之后仍余五项——R7/R8 的对话框可访问树与登录自启、30 个 pending PDF/HTML 的超时根因、release GUI 构建、清理与文档、回执。另有一条硬要求：`recieve` 这种拼写必须仍能搜到；若不能，要修代码而不是改测试。

### LC-25-1 拼错一个字母仍能搜到：判定为能力缺口，改代码

- **改动文件**：`src-tauri/src/search/fuzzy.rs`。
- **判定过程**：LC-24-B 的紧凑度闸门之后，name tier 只剩 `tight_match`（nucleo `atom.indices()`），本质是**子序列**匹配。拿四个变体对目标词 `receive` 各测一次：

  | 变体 | 差错类型 | 是否为 `receive` 的子序列 | 闸门后命中 |
  | --- | --- | --- | --- |
  | `recive` | 漏一个 `e` | 是（r,e,c,i,v,e 顺序不变） | 命中 |
  | `receve` | 漏一个 `i` | 是 | 命中 |
  | `recieve` | `i`/`e` 邻位换位 | **不是**（i 出现在 e 之前） | 不命中 |
  | `receieve` | 多一个 `e`（8 字 vs 7 字） | **不是**（比目标词长） | 不命中 |

  结论：**「拼错一个字母仍能搜到」在产品上成立、在实现上不成立**，失效的恰好是最常见的打字错误（邻位换位）。因此按「先判定、再修代码」的顺序处理：**改实现，不改测试**。原先「把 `recieve` 换一种拼法让它通过」的做法属于把回归写成通过，已撤销。
- **实现**：新增 one-edit 兜底，只在上一级子序列匹配失败后才跑。
  - `within_one_edit(needle, window)`：最优串对齐距离 ≤1（单替换 / 单插入 / 单删除 / 单相邻换位）；先跳过公共前缀，只比对剩余部分，避免整表 DP。
  - `typo_match(needle, haystack, buf)`：对 haystack 取长度 `n-1 / n / n+1` 的滑窗逐个比对，命中即返回；两侧统一小写（`flat_map(char::to_lowercase)`）。
  - `typo_needle(pattern)`：只对「恰好一个 atom 且非负向」的 pattern 启用，取 `atom.needle_text()` 小写；多 atom 的 AND 语义与 `-negative` 语义兜底层无法正确表达，直接不启用。
  - `MIN_TYPO_NEEDLE_CHARS = 4`：`mz` 这种 2 字查询的任一编辑都是别的真实文件名（`ma`、`nz`、`mzz`），必须继续走原闸门；`TYPO_SCORE = 0`：兜底命中恒排在子序列命中之后，正字永远赢过错字。
  - `score_entry` 增 `typo_buf: &mut Vec<char>` 与 `typo_needle: Option<&[char]>`（加 `#[allow(clippy::too_many_arguments)]`）；path 与 name 两级各自「先子序列、失败才兜底」，name 仍按 `name_score * 2` 加权；`search()` 一次性算出 needle，并行 `map_init` 的 state 从三元组扩到四元组，顺序路径同样带缓冲。
- **测试**（`kensaku-notes\logs2\fuzzy-tests.log`，**9 passed / 0 failed / 641 filtered out**，EXIT=0，4m40s 含编译 3m37s）：
  - 新增 `single_letter_mistakes_on_a_real_word_still_match`：`recieve` / `recive` / `receve` / `receieve` 四个变体全部命中 `receive.rs`，并断言不沾 `Cargo.toml` / `settings.json`（兜底不许扩散到 1 编辑以外的名字）。
  - 新增 `one_edit_fallback_never_widens_short_queries`：`mz` 仍不命中 `ma.md` / `nz.md` / `p83-menu-zoom.png`，`mz.py` 仍命中。
  - `near_typo_still_matches_a_dropped_or_repeated_letter` 只保留真正的子序列场景（`setings` / `carg`），`recive` 移入上面的四变体测试。
- **真实语料复核**（user-data，`logs2\lc25-typo-*.json`，limit 8）：
  - `bdy2024`（`y`/`d` 邻位换位，子序列不可能命中）→ `D:\library\_tmp\cn\byd2024.pdf` **FileName #1，score 0.998**；
  - `byd2024` 正字 → 同一文件 **Both，score 1.348**，高于错字版 → 兜底不改排序；
  - 负控：`recieve` 在真实语料只有内容层命中（有一篇 2006 年博客原文就写成 `recieve`），没有凭空造出文件名。
- **已知权衡**：1 编辑兜底对「任意子串的 1 编辑邻居」都生效，所以 `recive` 也会命中 `_hints_recovered.json`（`recive` ↔ `recove`，单替换）。这是 1 编辑语义的固有噪声，查询越短越明显；用 `TYPO_SCORE = 0` 与 4 字下限把它压在真命中之下，没有引入词典或词边界约束（避免新增外部依赖）。

### LC-25-2 对话框焦点：可访问名称、焦点陷阱、`aria-describedby`

- **改动文件**：新增 `src/lib/modalFocus.ts`；`src/components/PreviewDialog.tsx`、`src/components/DetailsDialog.tsx`；`src/components/CloseoutA11y.test.tsx`。
- **改动前**：两个对话框只有 `role="dialog" aria-modal="true" aria-label=…`，DOM 里没有任何焦点管理——Tab 会走回对话框背后的结果列表，关闭后焦点停在被卸载的节点上。
- **改动**：
  - `useModalFocus(container)`：mount 时记住 `document.activeElement`，把焦点移到框内第一个可聚焦元素（没有则聚焦带 `tabIndex={-1}` 的容器本身）；`keydown` 的 Tab / Shift+Tab 在首尾之间循环；`focusin` 把跑到框外的焦点拉回；unmount 时 `previous?.focus()` 归还。
  - `FOCUSABLE` = `a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])`，并排除 `aria-hidden`。
  - `PreviewDialog`：`ref` + `useModalFocus` + `useId()` 生成 `describedBy`（剥掉 React id 里的标点，`preview-…`），`aria-describedby` 指向 `${describedBy}-file` 与 `${describedBy}-path` 两个 `<p>`。
  - `DetailsDialog`：同样 `ref` / `aria-describedby="{describedBy}-file"` / `tabIndex={-1}`，文件名 `<p>` 带 id。
  - **顺带修掉一个焦点进框后才暴露的旧 bug**：`PreviewDialog` 的全局 keydown 原本对 Space / Enter 无条件 `preventDefault`，焦点一旦进框，在「关闭」按钮上按 Enter 会**同时**触发打开文件；改为先算 `onControl = target.closest('button, a[href], input, select, textarea, [role="button"]')`，Escape 永远关闭，Space / Enter 只在非控件上生效。
- **单测**（`CloseoutA11y.test.tsx` 新增 `dialog focus containment after LC-25`，自带 localHost/localRoot 以便断言 unmount 那一刻的焦点归还）：焦点进框、Tab 从末位绕回首、Shift+Tab 从首位绕到末、`trigger.focus()` 后被 `focusin` 拉回、unmount 后归还 trigger；详情框同样。jsdom 陷阱：`KeyboardEvent` 的 `cancelable` 默认 false，`preventDefault()` 不会让 `defaultPrevented` 变 true，断言会假失败，需显式 `cancelable: true`。结果：`logs2\fe-tsc-lc25.log` TSC EXIT=0；`logs2\fe-a11y-lc25.log` **6 passed / 0 failed**。
- **GUI 级可访问树核对**（窗口加载 `http://localhost:1420/` 指向本轮新构建的 `dist`，证据 `kensaku-notes\gui-test\snap-lc25-*.json`）：

  | 项 | 观察 |
  | --- | --- |
  | 预览框可访问名称 | UIA 出现 `window name=[预览]`，子树含 `button [打开]`、`button [关闭]` |
  | 详情框可访问名称 | UIA 出现 `window name=[详情]`，子树含文件名、`option [位置]/[大小]/[修改时间]` 与 `button [完成]`（框内唯一可聚焦控件） |
  | 焦点自动进入 | 打开详情后 `focused` = `button [完成]`；打开预览后 `focused` = `button [打开]` |
  | 焦点陷阱 | 预览框内连按 Tab：`打开` → `关闭` → `打开`（首尾循环，背后列表拿不到焦点） |
  | Escape 关闭 | `{ESC}` 后 `window [预览]` 节点消失，焦点回到 `document [Kensaku]` |

- **边界（如实记录）**：① UIA 没有 `aria-modal` 这个属性，`aria-modal="true"` 只能在 DOM 层核验（jsdom 的 `getAttribute` 断言仍在）；GUI 层能证明的是「对话框被暴露为带名字的独立 window 节点 + 焦点进框 + Tab 不得逃逸」。② 从右键菜单进入时 DOM 并未把焦点交给结果卡片，因此 GUI 层的「关闭后归还」只能观察到焦点回到 `document`，「归还到 trigger」由 jsdom 用例覆盖。③ `agent-desktop press` 在本机报 `ACTION_FAILED: Application has no verified keyboard focus`（而 `GetForegroundWindow()` 已确认前台就是 kensaku 主窗口），故 Tab / Escape 改用 `SendKeys` 在前台投递，投递前后用 UIA `focused` 复核。

### LC-25-3 PDF/HTML 提取超时：根因改判 + 早停预算 + skip 原因落库

- **改动文件**：`src-tauri/src/indexer/extract/pdf.rs`、`src-tauri/src/indexer/extract/mod.rs`、`src-tauri/src/indexer/content.rs`、`src-tauri/src/indexer/mod.rs`、`src-tauri/src/indexer/metadata_db.rs`；新增 `src-tauri/examples/extract_probe.rs`（测量用，不进产品路径）。
- **口径先对齐**：「30 个 pending」在当前 `metadata.db` 里**不是** `content_pending=1`（实测 0 行），而是 **`retry_count > 0` 恰好 30 行**（27 个 retry=1、3 个 retry=2；26 个 PDF + 4 个文本，其中 2 个 0 字节）。
- **逐文件实测**（`extract_probe.rs`，对 30 个文件各跑「无超时裸抽 + 生产路径」）：26 个 PDF **全部抽取成功**，裸跑 0.5–20.9 s（34.4 MiB/454 页 6.3 s；28.9 MiB/383 页 5.8 s；17.9 MiB/78 页 18.4 s；生产路径 20.9 s 最慢；9.5 MiB/180 页 0.5 s），`prod_retry=false`；**无一加密、无一纯扫描、无一字体缺 ToUnicode**；汇总 `# files=30 raw_total_s=148.4 raw_over_40s=0 prod_retry=0`（`logs2\extract-probe-before.tsv`）。
- **根因改判为「排队/背压」**：
  1. 提取槽位 `extraction_concurrency()` = `cores.saturating_sub(2).clamp(2,4)` = 4；`SlotPool::acquire` 等 `SLOT_WAIT_TIMEOUT = 30 s`，等不到即 `warn_slot_saturation` 并记 retry——**0 字节文本 1 ms 就能读完，却排在 34 MiB PDF 后面被饿死**，这是它留下 retry 的原因；
  2. 旧排序键 `(is_image, Reverse(modified), size)` 让刚下载的大 PDF 压在几 KB 旧笔记前面；
  3. 拿到槽位后才计时，`extraction_timeout_for` = PDF 45 s + 每 5 MiB 加 2 s（上限 120 s）；裸跑 5–20 s 的文件在 4 并发 + `crawl_mode=balanced` 节流 + 全盘遍历的 page-cache 压力下，墙钟被放大到超时线以上。**本轮现场复现**：机器上同时跑 release 编译时，同一个 10 MiB PDF 在隔离夹具里报 `Text extraction timed out after 47s; leaving pending`。
- **修复**：
  - `extract/pdf.rs`：`extract_pdf()` 保留无预算版本给测量与测试；生产走 `extract_pdf_with_budget(path, max_bytes, budget)`，循环内三重早停（`MAX_PDF_PAGES = 800` 页上限、字节上限、`budget` 时间），停止时追加 `\n... [read N of M pages: <what stopped it>]` 并带回 `truncated` / `pages_read`。
  - **连带 bug**：原 `is_scanned = page_count > 0 && full_text.trim().len() < 50`，预算早停时 `full_text` 为空会被误判成扫描件；改为 `&& !truncated`（「没读完」不等于「是扫描件」）。
  - `extract/mod.rs`：新增 `ExtractSkip { TooLarge, Encrypted, Scanned, Timeout, Busy, ParseError }`（`as_str()` → `too_large` / `encrypted` / `scanned` / `timeout` / `busy` / `parse_error`）与 `ExtractOutcome`；`extract_document_tracked` 返回 `(Option<DocumentExtract>, Option<ExtractSkip>)`，PDF 分支用 `timeout.mul_f32(0.75)` 作读页预算，`truncated` 时用 `crate::crashlog::info` 记 `pdf read stopped early: N of M pages`；0 字节文件直接返回「无文本」而不是 `parse_error`。
  - `indexer/mod.rs` + `content.rs`：`read_text_content_checked` 返回三元组 `(text, retry, skip)`；`retry_paths` 从 `HashSet` 改为 `HashMap<PathBuf, Option<&'static str>>`，**放弃重试时把原因写进 `content_skip`**，并把 `given_up_reasons` 汇总进日志（`N file(s) left pending for retry …, M given up on after 3 attempts (2 timeout, 1 too_large)`）；抽取成功时 `clear_content_skip`。
  - `indexer/mod.rs` 排序：`extract_sort_key = (is_image, size/1 MiB, Reverse(modified), size)`——文本先于图片、1 MiB 分桶内仍最新优先、跨桶小文件先行；单测 `crawl_orders_text_first_then_small_then_newest` 用「最新且 5 MiB」的作业断言它排在 3 个小文件之后（旧键下它排第一）。
  - `metadata_db.rs`：migration 增 `ALTER TABLE nodes ADD COLUMN content_skip TEXT`；新增 `set_content_skip`（`WHERE content_skip IS NULL OR content_skip <> ?2` 守护，避免每轮 crawl 白写 2.3 万行）、`clear_content_skip`、`content_skips()`。
- **验证**：
  - 单测 `pdf_budget_stops_early_and_names_the_limit`（budget=0 → `truncated`、`pages_read=0`、文本含 `read 0 of 3 pages: time budget`、`!is_scanned`）、`pdf_without_budget_reads_every_page`；全量 lib `logs2\full-test-lc25.log` **638 passed / 0 failed / 14 ignored**（基线 634，+4）。
  - 隔离夹具（`kensaku-notes\lc25-skip-fixture`，5 个文件：60 MiB 假 PDF、1 KB `.md`、0 字节 `.txt`、内容不是 PDF 的 `broken.pdf`、9.6 MiB 真 PDF），用本轮重编的 CLI 跑一次 `index`（`logs2\lc25-fixture-crawl4.log`，EXIT=0），`metadata.db` 实测：`huge.pdf → too_large`、`broken.pdf → parse_error`、`plain.md → (none)`、`empty.txt → (none)`、`real.pdf → (none)`，五行 `content_pending=0`、`retry_count=0`。
  - user-data 复跑：`scan: walk finished with 24868 entries in 49.9s` → `metadata pass … 0 pending, 4 queued for extraction` → `extraction finished 4 file(s) in 0.9s (4 with text)` → `crawl finished in 53.6s`。复跑后普查（`logs2\lc25-census.txt`）：**`content_pending` 1 → 0**、`retry_count>0` 仍 30（历史累加、成功不清零）、`content_skip` 全表 `(none)`。抽查这 30 个里的 4 个，内容层确实在索引里：`byd2024.pdf`（`search byd2024` → Both 1.348）、`600000_2025.pdf`（`比亚迪` / `净资产收益率` → Content）、`600048_2020.pdf`、`600048_2024.pdf`（`中信证券` → Content）——**这 30 个不是内容缺失，而是重试计数留下的历史痕迹**。
- **未覆盖**：「第 3 次放弃 → 写 `content_skip = timeout`」这条运行时路径本轮没有被自然触发（夹具里的 `real.pdf` 在机器空闲后第一次 crawl 就成功了）；该分支由代码与 `ExtractSkip` 枚举保证，`too_large` / `parse_error` 两条已有夹具实测，`timeout` 仅单测与代码层覆盖。

### LC-25-4 release 构建、启动冒烟与登录自启

- **改动文件**：无源码改动（纯构建与运行时取证）。
- **构建**：`bun run build`（`logs2\fe-dist-lc25.log`，EXIT=0）→ `cargo build --release --bin kensaku`（`logs2\build-release-lc25.log`，**EXIT=0，41m26s**，4 job 并行）。产物 `E:\My_New\Sampan-Pro\kensaku-build\target-msvc\release\kensaku.exe`，**41 558 528 B**（21:43:28），SHA256 `2DF7EB76D50258386B88F9E7067957E893FB3BCCDDAA3414FDD3A711943CCAA0`。debug 三件套同步重编：`kensaku.exe` 20:54、`kensaku-cli.exe` / `kensaku-daemon.exe` 21:48。
- **启动冒烟**（release exe，`KENSAKU_DATA_DIR=…\user-data`）：窗口 `Kensaku` 1402×1016 出现、无 console 窗口、`is_focused=true`；索引 `walk finished with 24869 entries in 17.9s` → `metadata pass 0.4s (0 new, 0 pending, 0 queued)` → `crawl finished … 18.6s`；搜索 `byd2024` → **5 条结果**，首卡 `byd2024.pdf 9.6 MB`，底栏 `24,869 个文件`（`gui-test\snap-lc25-release-search2.json`）。
- **登录自启**：在 release GUI 的设置页用 `TogglePattern` 打开「登录时启动」，注册表随即出现 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → `kensaku = "E:\My_New\Sampan-Pro\kensaku-build\target-msvc\release\kensaku.exe" --autostart`（`logs2\lc25-autostart-toggle2.log`，`delivered_verified`，`states=["checked"]`）。随后用该命令行启动模拟登录：进程存活、`list-windows` 返回**空数组（无任何窗口）**、`GetForegroundWindow()` 在启动前后**同一 hwnd/pid，焦点未被抢**。再切回关闭：值被删除，Run 键里不再有 kensaku（`logs2\lc25-autostart-off.log`，`delivered_verified`）。
- **边界**：托盘图标本体在 UIA 树里看不到，只能证明「进程存活 + 零窗口 + 未抢焦点」；「真实登录会话」用 Run 键同款命令行 + 重启外推，不是真的注销重登。debug 构建在 `cfg!(debug_assertions)` 下 `set_autostart` 直接返回，故自启只能在 release 上验证。

### 回滚

`git revert 29e7dd8`（单个提交，含上述四段）。逐段回滚：`git checkout 437e209 -- <文件>`。数据层无需回滚：`content_skip` 为新列，旧版本代码忽略该列；`retry_count` 语义未变。

### 重放顺序（补充）

`… → 92b5618 → (LC-21 台账) → ac7fa49 (LC-22) → 88f5a66 (LC-23/LC-24-A/LC-24-B 代码) → eeab61f (LC-23/24 台账) → 576768d (LC-24-C 代码) → 437e209 (LC-24-C 台账) → 29e7dd8 (LC-25 代码) → LC-25 台账提交（`docs: LC-25 ledger entry`）`

### 重放顺序（rebase / cherry-pick 链）

上游基线 `2217a30` 之后，WP6 起的收尾提交按此顺序重放：

`361a04f` → `5bcd9de` → `62cd150` → `8bdcdcb` → `0664287` → `4464b2c` → `ba516f8` → `70d9f09` → `92b5618` → （LC-21 台账 `docs: LC-21 ledger entry`）

（LC-01..LC-07 为更早的 wp1..wp5 接线提交，已在分支历史内；重放时按本文件顺序逐条 cherry-pick。）

---

## LC-26 收尾五项：`--json` 编码加固 + `snippet_truncated`、`retry_count` 清零、重建与待推送范围（提交 `2dae3e9`）

**触发**：LC-25 之后的五项边角——① `kensaku-cli search --json` 的 snippet 截断产生非法 JSON；② `retry_count` 成功后不清零；③ 收尾核对（debug / release 重编到 HEAD、全量 lib、smoke 18/18、注册表与进程、夹具归档）；④ 不 push，列出 `2217a30..HEAD` 的待推送提交；⑤ 文档与回执。

### LC-26-1 `search --json` 非法 JSON：根因改判为管道按 GBK 解码，输出改纯 ASCII + `snippet_truncated`

- **复现与根因**：旧二进制的 `search mz --json` 原始字节是**合法 UTF-8 JSON**——夹具 4381 B（`logs2\lc26-fixture-mz-before.json`）、user-data 85917 B（`logs2\lc26-cli-mz-before.json`），`json.loads(raw.decode('utf-8'))` 均通过。同一份字节按 cp936（GBK）解码才坏：严格解码直接 `UnicodeDecodeError`；宽松解码（`errors='replace'`，管道读取器的典型行为）报 `JSONDecodeError: Expecting ',' delimiter: line 98 column 42`（夹具）/ `Expecting property name enclosed in double quotes: line 448 column 45`（user-data），见 `logs2\lc26-before-after-encodings.txt`。机制：GBK 双字节字符的尾字节可以是 0x5C（`\`），把 `\"` 的转义反斜杠吞掉，留下裸引号。即缺陷不在 `serde_json` 序列化，而在**输出不是代码页自洽的**：任何按 cp936 解码 native stdout 的 Windows 管道都会打坏含中文 + 引号的记录。
- **改动（`src-tauri/src/cli.rs`）**：新增 `render_json<T: Serialize>` + `escape_non_ascii`——`to_string_pretty` 之后把每个非 ASCII 字符写成 `\uXXXX`（BMP 之外写 UTF-16 代理对），`run_search` / `run_state` / `run_index` 三个 `--json` 分支统一走它。输出纯 ASCII，与任何 ANSI 代码页自洽；默认（非 `--json`）的 `path<TAB>score<TAB>snippet` 文本输出不变。
- **`snippet_truncated`**（与 MCP search 工具同名字段）：`content.rs::SnippetHit` 增 `truncated`——`hit_from_text` 为 `safe_start > 0 || safe_end < text.len()`，`delimited_row_hit` 为 `row.len() > ROW_SNIPPET_BYTES`；`search/mod.rs::SearchResult` 增 `#[serde(default)] pub snippet_truncated: bool`，`search_response_with_snippets` 写 `hit.truncated`（5 处 `SearchResult` 字面量补 `false`）；`src/types.ts` 同步可选字段；`docs/AGENTS.md` CLI 段说明纯 ASCII 输出与 `snippet_truncated`。
- **顺带修掉的切片越界隐患（`content.rs::span_in_cleaned`）**：原先拿 `cleaned.to_lowercase()` 的字节偏移直接切 `cleaned`（`İ` 小写成 `i`+组合点，字节/字符长度都会变，偏移可能落在字符中间 → panic）。改为逐字符小写并记录每个小写字符来自 `cleaned` 的哪个字符，span 恒落在字符边界上，且对这类文本仍精确。
- **单测（6 条，全部在默认 feature `cargo test --lib` 内）**：
  - `cli.rs`：`json_output_stays_ascii_and_round_trips_chinese_quotes_newlines_and_long_text`（中文 / 双引号 / 反斜杠 / 制表 / CRLF / emoji / «» / 400×CJK 长串的 `SearchResponse` 往返，断言纯 ASCII、`\uXXXX` 与代理对、往返后字段相等，以及不带 `snippet_truncated` 的旧记录仍可反序列化为 `false`）、`ascii_json_is_left_byte_identical`；
  - `content.rs`：`snippet_hit_marks_clipped_windows_and_keeps_short_text_whole`（短文本不截断；双侧 / 单侧截断与 `...` 对应；长 CSV 行截断；短行不截断）、`span_in_cleaned_tolerates_lowercase_length_changes`（`İstanbul needle` 的 span 精确等于 `(12, 18)`）；
  - `metadata_db.rs`：见 LC-26-2。
- **实测（本轮重编的 debug `kensaku-cli.exe`，10:44:06 / `280C4DC5…52DF`）**：
  - 夹具 `kensaku-notes\lc26-json-fixture`（生成器 `py\lc26_json_fixture.py`；`mz-中文引号换行.txt` 含 `*mz*`、双引号、反斜杠、制表、`\r\n`、emoji；`mz-超长单行.txt` >64 KiB 单行；`mz-weird.json` 内含中文 / 引号 / 换行 / emoji）：`search mz --json --limit 20` → 3 条 Both，4638 B、`ascii_only True`，utf-8 / cp936 / cp936(replace) 三种解码全部合法且载荷逐字段相等（`logs2\lc26-fixture-verify-after.txt`、`lc26-fixture-mz-after.json`）；`mz-中文引号换行.txt` snippet 48 字 `truncated True`，`mz-weird.json` 89 字 `True`，`mz-超长单行.txt` snippet `None` `False`（见「已知边界」）。
  - PowerShell 管道 `kensaku-cli search mz --json | python -c "import json,sys;json.load(sys.stdin)"`：夹具 `FIXTURE_PIPE_OK 3 [True, False, True]`，user-data `USERDATA_PIPE_OK 226 100`（`logs2\lc26-pipe-fixture-after.txt`、`lc26-pipe-userdata-after.txt`）。
  - user-data（`--limit 100`）：93712 B、`ascii_only True`、100 条全部带布尔 `snippet_truncated`（3 条 `True`）、cp936 解码后与 utf-8 载荷相等（`logs2\lc26-userdata-verify-after.txt`、`lc26-userdata-mz-after.json`）。
  - `state --json` 521 B（`E:\\\u8003\u7814` 转义），ASCII（`logs2\lc26-state-after.json`）；夹具 `index --json` ASCII。
- **已知边界（未修，记为 NOT RUN）**：`mz-超长单行.txt` 的单行 >64 KiB 且 `mz` 在 64 KiB 之后，`snippet_hit` 读窗 `SNIPPET_READ_LIMIT = 64 KiB` 只能读到首 64 KiB，命中后再回文本里找找不到 → snippet 为 `None`（`snippet_truncated` 为 `False`）。既有行为，本轮不改（放大读窗或流式定位属另一项改动）。

### LC-26-2 `retry_count` 成功后不清零：影响评估 + 成功清零 + 一次性迁移

- **影响评估**：`retry_count` 只在 `indexer/metadata_db.rs` 内读写（`grep -rn retry_count src-tauri/src` 除该文件外 0 命中）；不进 `state --json`、`doctor`、MCP 或任何 UI 字段（前端底栏「N 个问题」来自 `doctor.summary.warn+fail`，与它无关），`content_pending` 也没有展示字段。所以那 30 行「历史痕迹」不会误导 UI 或 `content_pending` 计数；但语义上仍是错的（成功之后计数应归零），并且会被后来的「pending 统计 / 放弃计数」口径误读，因此修掉。
- **改动（`src-tauri/src/indexer/metadata_db.rs`）**：
  - `clear_content_pending` 的 SQL 改为 `UPDATE nodes SET content_pending = 0, retry_count = 0 WHERE path = ?1`。成功路径（`indexer/mod.rs` 1035 name-only、1457 抽取成功、1540 pending_images 收尾）本来都走它。
  - 放弃路径走 `record_retry`（达到 `MAX_EXTRACTION_ATTEMPTS = 3` 时置 `content_pending = 0` 并返回 false，随后 `set_content_skip`），不经过 `clear_content_pending`，故放弃行的 `retry_count = 3` 保留。
  - `open_at` 增一次性清扫：`meta.retry_count_semantics` 缺失/不为 `'2'` 时执行 `UPDATE nodes SET retry_count = 0 WHERE retry_count > 0 AND content_pending = 0 AND content_skip IS NULL`，随后写入 `'2'`，之后不再执行。
- **权衡（如实记录）**：LC-25 之前被放弃但没有 `content_skip` 的旧行（`pending = 0`、`retry_count = 3`、`skip IS NULL`）会被这次清扫归零。这类行不再被重试靠的是 `content_pending = 0` 而不是 `retry_count`，所以归零可接受；LC-25 起放弃行一律带 `content_skip`，不会再被清扫。
- **单测**：`retry_count_resets_on_success_and_survives_a_give_up`（两次失败后成功 → 0；三次失败放弃 → 保留 3 且 `pending = 0`；仍 pending → 保留计数）、`open_sweeps_stale_retry_counts_once_keeping_pending_and_skipped_rows`（无标记的旧库重开后：普通行清零、pending 行保留、有 skip 行保留；再次打开不动新计数，标记为 `'2'`）。
- **user-data 实测**：清扫前备份 `kensaku-notes\backup\metadata.db`；新 CLI 打开后 `logs2\lc26-census.txt`：`files=23490 content_pending=1 -> 0 retry_count>0 -> 0`、`content_skip` 全 `(none)`；`logs2\lc26-meta-check.txt`：before `(retry>0=30, pending=0, skip=0)`（27×1、3×2）→ after `(0, 0, 0)`，meta 出现 `('retry_count_semantics', '2')`，其余键（`embedding_dim` / `image_hash_version` / `model_id`）不变。

### LC-26-3 收尾核对

| 项 | 结果 |
| --- | --- |
| 全量 lib（默认 feature） | **644 passed / 0 failed / 14 ignored**，EXIT=0（`logs2\full-test-lc26.log`；LC-25 基线 638，+6）。复测时既有用例 `orphan_sweep_with_grace_keeps_young_files_and_managed_segments` 在并行满载下失败过一次（`deleted=1` vs 0；该用例本轮未改），单跑与整套复跑均通过，留观 |
| 定向 7 条 | 7/7 passed（`logs2\lc26-focused.log`） |
| 前端 | `tsc --noEmit` EXIT=0（`logs2\fe-tsc-lc26.log`）；`vitest run src/components/CloseoutA11y.test.tsx` **6 passed**（`logs2\fe-a11y-lc26.log`；release 编译占满 4 job 时 forks worker 60 s 起不来，构建结束后复跑 13 s 通过，非测试失败）；`bun run build` EXIT=0（`logs2\fe-dist-lc26.log`） |
| smoke | **18 passed / 0 failed**，SMOKE_EXIT=0（`logs2\smoke-lc26.txt`） |
| debug 重编 | `kensaku.exe` 57,401,344 B 10:40:35 `687054F5BB569DB98AB71110610396F9AAF692568A96B2DF0897854944D05864`；`kensaku-cli.exe` 67,089,920 B 10:44:06 `280C4DC57C70BE1D41DB1B93B6974522D444C6EDF155F4C9E64B561A66D652DF`；`kensaku-daemon.exe` 66,583,040 B 10:44:09 `96ED20BEFFD48B76DB5EC92E72D48AA80F819835C4263FA3E8794C2197E73DB6`（`logs2\build-debug-lc26.exit` GUI=0 CLI=0 6m21s） |
| release 重编 | `kensaku.exe` **41,559,040 B** 10:59:50，SHA256 `F71D4A343A7463ED1815A2BE4A2680C00AC2E5CA939E55335BA788080AF283FC`（`logs2\build-release-lc26.exit` EXIT=0 15m28s；依赖已编译，仅重编 kensaku crate） |
| release 轻量冒烟 | 以夹具数据目录启动：进程存活、窗口标题 `Kensaku`、`Responding=True`、crawl 0.1 s 完成、强制结束后无残留（`logs2\lc26-release-smoke.txt`）；未重跑 UIA 窗口级交互（本轮无 UI 改动） |
| 注册表 | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 12 个值，无 kensaku 项 |
| 进程 | 无 kensaku 进程；无 `python -m http.server`，1420 端口无监听 |
| 夹具 | `gui-test\data` 已于 LC-23 归档为 `gui-test\fixture-data-archived-20261218`，没有新的 live 夹具目录落在仓库或 `gui-test`；LC-26 夹具在仓库外 `kensaku-notes\lc26-json-fixture`（3 个文本文件 + 索引，作证据保留） |

### 回滚

代码与台账各一个提交：`git revert 2dae3e9`（代码；台账提交 `docs: LC-26 ledger entry` 单独 revert）。数据层无需回滚：`retry_count_semantics = '2'` 只是清扫标记，旧代码忽略该键；被清零的 30 行历史计数可用 `kensaku-notes\backup\metadata.db`（清扫前副本，与 `user-data\metadata.db` 同目录结构）覆盖恢复。`snippet_truncated` 为新增响应字段，旧调用方忽略。

### 重放顺序（补充）

`… → 29e7dd8 (LC-25 代码) → 13ffbbb (LC-25 台账) → 2dae3e9 (LC-26 代码) → LC-26 台账提交（`docs: LC-26 ledger entry`）`

---

## LC-27 收尾六项：>64 KiB 单行 snippet 流式定位、orphan 清扫测试去墙钟、`content_skip=timeout` 运行时落库、release UIA 冒烟、待观项归档与重建（提交 `sampan: LC-27 — byte-offset snippet window on long single-line files, deterministic orphan sweep test, extraction timeout override`）

**触发**：LC-26 遗留与新增六项——① `>64 KiB` 单行文件的 snippet 为 `None`；② `orphan_sweep_with_grace_keeps_young_files_and_managed_segments` 在并行满载下偶发失败（`deleted=1` vs 0）；③ `content_skip=timeout` 缺运行时落库证据；④ release `kensaku.exe` 的 UIA 窗口级冒烟；⑤ `.managed.json` 偶发丢条目与旧窗口 `w-3475824` 消失只归档不改代码；⑥ 文档三件套、重建 debug/release、全量 lib 与 smoke、列待推送范围（不 push）。

### LC-27-1 `>64 KiB` 单行文件 snippet 为 `None`：按命中字节偏移流式定位，只读命中窗口

- **复现与根因**：`content.rs::snippet_hit` 纯文本分支只读文件头 `SNIPPET_READ_LIMIT = 64 KiB`；夹具 `mz-超长单行.txt`（343,226 B 单行，`mz` 落在字节 171,601）命中在 64 KiB 之后，命中文本里找不到命中词 → `None`（LC-26 §LC-26-1「已知边界」）。
- **改动（`src-tauri/src/indexer/content.rs`）**：
  - 快路径不变：读头 64 KiB，`hit_from_text` 命中即返回。未命中且文件长于 64 KiB 时进入流式定位：`find_match_after(file, scan_end, from, query)` 从 `SNIPPET_READ_LIMIT - SNIPPET_SCAN_BACKOFF(64)` 起（回退 64 B，使跨 64 KiB 边界的多字节字符整字解码），以 `SNIPPET_SCAN_CHUNK = 32 KiB`、相邻块重叠 `query_overlap_bytes(query)`（取最长词，clamp 64 B..16 KiB）分段扫描，扫描上限 `SNIPPET_SCAN_LIMIT = 16 MiB`（`scan_end = min(len, from + 16 MiB)`，之外返回 `None`，不整文件读入）；命中后经 `DecodedChunk::raw_offset` 把解码偏移还原成文件绝对字节偏移。
  - `decode_chunk_lossy(&[u8]) -> DecodedChunk { text, runs: Vec<(decoded_start, raw_start, len)>, consumed }`：合法 UTF-8 run 逐段记录映射，非法字节替换为 U+FFFD，块尾不完整序列不消耗（`consumed` 不落在字符中间，下一块连同后续字节重读）；`read_at` 读定长窗口。
  - `snippet_hit_at_offset(file, len, pos, term_len, query)`：只读 `[pos - SNIPPET_WINDOW_MARGIN, pos + term_len + SNIPPET_WINDOW_MARGIN]`（`SNIPPET_WINDOW_MARGIN = 2048`，两端截到文件范围），窗口内 lossy 解码后重新找命中，`hit_from_text_at(text, pos, term, clipped)` 生成 snippet / span；`clipped = (窗口起点 > 0, 窗口终点 < 文件长 || 块尾有未消耗字节)`；定位用 `file_line_column(file, offset)` 以 64 KiB 块扫描前缀计 1-based 行与字符列（`\n` 换行，非 `0x80` 续字节计列），`page` / `marker` 置 `None`。
  - `hit_from_text` 拆为 `hit_from_text`（签名不变）与 `hit_from_text_at(text, pos, term, clipped: (bool, bool))`。
- **边界与权衡**：
  - 调用方 `ContentMatch` 不带字节偏移，实际路径是「在文件中检索命中词」；扫描上限 16 MiB 意味着首个命中在 64 KiB + 16 MiB 之后的纯文本文件仍返回 `None`，查询路径不做整文件读入。
  - `.md` / `.markdown` 分支仍走 `extract_text(path, SNIPPET_READ_LIMIT)`，未改。
  - CSV / TSV 行级片段与提取缓存分支不变。
- **单测（`indexer::content::tests`，4 条）**：
  - `snippet_hit_finds_match_past_the_64kib_head_on_a_single_line`：70 KiB `a` + `needle` + `b`，断言 snippet、span、`line = 1`、`column = 70 × 1024 + 1`；
  - `snippet_hit_streams_across_multibyte_utf8_boundaries_past_64kib`：`"中".repeat(22000)` + `needle`（64 KiB 边界与 2048 B 窗口边距都落在字符中间），断言 snippet 无 U+FFFD、列号正确；
  - `snippet_hit_handles_crlf_and_a_term_straddling_the_64kib_edge`：`nee` 在 64 KiB 末尾、`dle` 在下一块；以及 `x`×70 KiB + `\r\nline2 needle more\r\n` + `y`×70 KiB，断言行 2 列 7 且 snippet 不含 `\r\n`；
  - `snippet_hit_returns_none_when_the_term_is_absent_past_the_head`。
  - 辅助：`write_temp_txt(tag, bytes)`、`marked(hit)`。
- **实测**：夹具 `kensaku-notes\lc26-json-fixture`（未改动），重编 debug `kensaku-cli.exe` `search mz --json --limit 20` → 3 条 Both、5126 B、`ascii_only True`、5 项 CHECK 全 true（`logs2\lc27-fixture-verify-after.txt`、`lc27-fixture-mz.json`）；`mz-超长单行.txt` snippet 49 字（`...长长长长长长长长长长长长长 mz 中文内容测试数据长长长长长长长长长长长长长长中文内容...`）、`snippet_truncated True`、snippet 内 span 17..19、`location = {line: 1, column: 57202}`（= 171,601 / 3 + 1）；`mz-中文引号换行.txt` 48 字、`mz-weird.json` 89 字保持不变。

### LC-27-2 `orphan_sweep_with_grace_keeps_young_files_and_managed_segments` 偶发失败：测试对「在飞 merge 输出」的模拟失真

- **复现**：`kensaku-notes\run-lc27-orphan-loop.ps1`（20 次顺序 + 4 并发 × 5 轮，并行阶段另起 4 个 CPU 空转进程）。修复前顺序 20/20 通过、并行 **5/20 失败**，全部是 `content.rs` 的断言 `a registered segment file is not an orphan`（left 1, right 0）（`logs2\lc27-orphan-prefix-repro.txt`）。
- **根因**：测试在 `index.commit()` 之后用 `Directory::atomic_write("2222…store")` 伪造「在飞 merge 的输出」并登记进 `.managed.json`。该文件不在 tantivy 的 `list_all_segment_metas` 中，而 commit 排队了一次异步 `writer.garbage_collect_files()`——tantivy 的 GC 取 `managed − list_files()`（段文件 + `meta.json`），晚到时把该伪造文件当垃圾删除（文件尚未落盘也照样记入 `deleted_files`），并从内存 managed 集与 `.managed.json` 移除条目。随后测试的 `sweep_orphan_segments()` 看到文件既非 live 也不在 managed → `deleted = 1`。顺序执行时 GC 线程通常先于 `atomic_write` 跑完，并发 + CPU 负载下 GC 晚到才命中窗口。生产路径的真实在飞 merge 输出被 `list_all_segment_metas` 追踪，GC 不会收——是测试模拟不忠实，不是 sweep 代码竞态。
- **改动**：
  - `content.rs`：`sweep_orphan_segments_older_than(min_age)` 委托给私有的 `sweep_orphan_segments_as_of(min_age, now: SystemTime)`——整次目录枚举共用同一个 `now`，龄限判定为 `now.duration_since(mtime).ok().is_some_and(|age| age >= min_age)`（未来 mtime 永不过龄）；公开方法传 `SystemTime::now()`，跳过条件（活段 / managed / 龄限）语义不变。
  - 测试：不再读墙钟——固定 `t0 = UNIX_EPOCH + 1_700_000_000 s`，孤儿写盘后 `set_modified(t0)`；`now = t0 + 1 s`、`t0 + ORPHAN_SWEEP_MIN_AGE - 1 s`、`t0 - 60 s`（时钟漂移）均不删，`now = t0 + ORPHAN_SWEEP_MIN_AGE` 恰在边界删 2 个；伪造 managed 文件之前先 `writer().write().garbage_collect_files().wait()` 排空已排队的 GC（segment updater 串行执行任务，等新任务完成即等完旧的）；断言信息附 `managed={managed_now:?}`。
- **复测**：修复后两轮 `run-lc27-orphan-loop.ps1` 各 `phase1_seq: 20 runs, failures=0` + `phase2_par: 20 runs (4 concurrent x 5 rounds) under 4 busy procs, failures=0`（`logs2\lc27-orphan-stability-run1.log`、`logs2\lc27-orphan-stability.log`）。

### LC-27-3 `content_skip=timeout` 的运行时落库：测试用超时覆盖 `KENSAKU_EXTRACT_TIMEOUT_MS` + `slow.docx` 夹具

- **为什么需要覆盖**：默认抽取超时 `extraction_timeout_for(file_size, is_ocr)` 为 15–120 s；要让一次抽取真的超时，需要体积 / 页数极大的夹具。PDF 有早停（800 页 / 字节 / `timeout × 0.75`），docx 没有自带时限（只有 2M 事件上限与文本上限），因此引入测试用环境变量覆盖：只在运行期读取，不写配置、不落盘、不进 `docs/AGENTS.md`（不属于用户配置；说明处为本台账与 `kensaku-notes\RESUME.md`）。
- **改动（`src-tauri/src/indexer/extract/mod.rs`）**：`pub const EXTRACT_TIMEOUT_ENV: &str = "KENSAKU_EXTRACT_TIMEOUT_MS"`；`parse_timeout_override(Option<&str>) -> Option<Duration>`（`trim` 后按十进制 `u64` 毫秒解析，仅 `> 0` 生效；未设、`0`、负数、非数字、空串一律回落到计算值）；`extraction_timeout_override()` 读环境变量；`extract_document_tracked` 内 `let timeout = extraction_timeout_override().unwrap_or_else(|| extraction_timeout_for(file_size, is_ocr));`。常量文档注释标注 test-only。
- **单测**：`extract::tests::timeout_override_accepts_only_positive_milliseconds`（`150` → 150 ms、`" 25 "` → 25 ms；`None` / `0` / `-5` / `abc` / `""` → `None`）。
- **夹具**：`kensaku-notes\lc27-timeout-fixture`，生成器 `kensaku-notes\py\lc27_timeout_fixture.py setup|report|reset <root>`：`files\slow.docx` 717,834 B（280,000 段 `slow-doc-paragraph-000000…`，`word/document.xml` 约 17.6 MB，zip 后约 700 KB）；`data\config.json` 取自 `user-data\config.json` 模板，`watched_dirs = […\lc27-timeout-fixture\files]`、OCR / 语义关闭、`content_max_text_bytes = 4,000,000`。
- **实测（重编 debug `kensaku-cli.exe`）**：
  - 基线不设覆盖：`kensaku-cli index` 27 s，`extraction finished 1 file(s) in 4.5s (1 with text)`，`pending 0 retry 0 skip None`（`logs2\lc27-timeout-baseline.out`）——抽取能完成，只是超过 50 ms。
  - `data` 重设后 `KENSAKU_EXTRACT_TIMEOUT_MS=50` 反复 `kensaku-cli index --timeout 300`：第 1 次 `pending 1 retry 1 skip None`，第 2 次 `pending 1 retry 2 skip None`，第 3 次 **`pending 0 retry 3 skip timeout`**；stdout 含 `[Kensaku] Text extraction timed out after 0s; leaving pending: …slow.docx`（毫秒覆盖下 `as_secs() = 0`）与前两次的 `1 file(s) left pending for retry (timeout or busy)`（`logs2\lc27-timeout-runs.txt`、`logs2\lc27-timeout-run{1..8}.out`）。
  - 状态保持：随后两次不带覆盖的 crawl，`data\kensaku.log` 为 `metadata pass … 0 pending, 0 queued for extraction` / `extraction start — 0 file(s) queued`（时间戳 1797824768、1797824776）；`lc27_timeout_fixture.py report` → `slow.docx 717834 pending 0 retry 3 skip timeout`。不再无限 pending。
- **已知边界（观测，未修）**：`kensaku-cli index` 在全新 `data` 目录上有时会在 crawl 注册前以 `files: 0` 提前退出（本轮 run 1/2/4 如此，未计入 retry），重跑即可——既有 CLI settle 检测行为，不是本轮改动引入。

### LC-27-4 release `kensaku.exe` 的 UIA 窗口级冒烟（内嵌 dist 构建）

- **两次 release 构建，如实记录**：
  - `kensaku-notes\build-lc27.ps1 -Target release`（无 feature，与 LC-25/26 一致）：`cargo build --release` 17m19s，产物 41,617,920 B 12:19:38 `7E463A12…3678`（`logs2\build-release-lc27.log/.exit`）。启动后 WebView 报 `chrome-error://chromewebdata/`，document 为 `localhost`（`gui-test\snap-lc27-release-deverr.json`）——没有 `tauri/custom-protocol` 时 `tauri-build` 保留 `devUrl = http://localhost:1420`，而本机 TCP 1420 落在 WinNAT 排除端口段 1332–1431（`netsh interface ipv4 show excludedportrange protocol=tcp`；`winnat`、`hns` 运行中），本地服务无法绑定（`PermissionError WinError 10013`，`logs2\lc27-http-server.err.log`）。
  - `kensaku-notes\build-release-lc27-embed.ps1`（新）：release 分支加 `--features tauri/custom-protocol`（先试 `--features custom-protocol` 报 `the package 'kensaku' does not contain this feature`，改用带 crate 前缀的写法），20m13s EXIT=0，产物 **42,420,736 B 12:45:22 `6D062F51…CE68`**（`logs2\build-release-lc27-embed.log/.exit`）——内嵌 `dist`（10:37 构建物，本轮无前端改动），不依赖 1420。**此内嵌版为 LC-27 交付的 release**；`7E463A…` 为 superseded。
- **窗口级步骤**（全记录 `logs2\lc27-release-uia-smoke.txt`；数据目录 `kensaku-notes\lc27-gui-fixture\data`，pid 5396，窗口 `w-3408572`，document `http://tauri.localhost/`）：

| 步骤 | 动作 | 结果 | 证据（`kensaku-notes\gui-test\`） |
| --- | --- | --- | --- |
| 启动 | `Start-Process release\kensaku.exe`（`KENSAKU_DATA_DIR` 指向夹具） | 窗口 `Kensaku`，首页「最近 3 项」（含 `mz-超长单行.txt`），底栏 4 个文件 / 2 个问题 | `snap-lc27-release-start.json`、`shot-lc27-release-home.png` |
| 聚焦搜索 | `agent-desktop set-value '@sid:eN' 'mz'` | `delivered_verified`，`3 条结果`；`mz-超长单行.txt` 卡片 snippet 含 `…长长长长长长长长长长长长长 mz 中文内容测试数据长长长长…`（LC-27-1 在 GUI 层的佐证） | `snap-lc27-release-search.json`、`shot-lc27-release-selected.png` |
| 预览打开 / Esc 关闭 | 点击结果卡（选中）→ `SendKeys ^y` → `SendKeys {ESC}` | 出现 `window [预览]`（`button [打开]` focused / `button [关闭]`）；Esc 后 `window [预览] count=0`，回到 `3 条结果` + 搜索框 `mz` | `snap-lc27-release-ctx.json`、`shot-lc27-release-preview.png`、`snap-lc27-release-preview-closed.json` |
| 设置 Stepper 保存 | 设置页 → 通用 tab → 滚动（`SendKeys {PGDN}`×3）→ `mouse-click --xy "1691,854" --headed` 点「名字检索线程数」的「增加」→ `click '@sid:e28'`（保存） | 值 `4` → `5`（`statictext [5]`、`增加` focused、`保存` 变可用）；保存后 `data\config.json` 的 `name_search_threads` = **5**（写入 12:55:54，`max_results` 仍 50） | `snap-lc27-release-settings-scrolled.json`、`snap-lc27-release-settings-stepped.json`、`shot-lc27-release-settings-saved.png` |
| 收尾 | `close-app kensaku.exe` 超时（「关闭后继续运行」开启，进程留托盘）→ `Stop-Process -Id 5396 -Force` | 无 kensaku 进程与窗口；`data\config.json` 由 `config.orig.json` 还原（`name_search_threads = 4`） | `logs2\lc27-release-uia-smoke.txt` |

- **UIA 取证要点**：snapshot 需 `--max-depth 30`（默认 10 截断到 e3）；`click` / `scroll` / `scroll-to` 对同名「增加 / 减少」报 `AMBIGUOUS_TARGET`；`mouse-wheel --headed` 返回 ok 但设置页未滚动；`SendKeys {PGDN}` 有效；`click` 对唯一名「保存」可用；`set-value` 对 React 搜索框有效；两个 Stepper 在「通用」tab 下方（不在「搜索」tab）。
- **结论**：release（内嵌版 `6D062F51…`）在启动 / 搜索 / 预览 Esc / 设置 Stepper 保存四项上与 debug 行为一致，PASS。存档截图 `gui-test\shot-lc27-release-settings-saved.png`（设置项）与 `gui-test\shot-lc27-release-preview.png`（主图）。

### LC-27-5 两项待观（不改代码）：`.managed.json` 偶发丢条目、旧窗口 `w-3475824` 消失

| 项 | 状态 | 依据 | 下次排查的日志 / 探针 |
| --- | --- | --- | --- |
| `.managed.json` 偶发丢条目（段文件不在 managed 却在盘上） | **已缓解 / 待观** | 运行时清扫按「活段 + managed + 龄限」三重条件兜底，LC-24-C 起常驻采样 `orphanIds=0`、索引体积稳定（TRACE §16；`logs2\lc24d-growth.txt`）；本轮不改代码，生产路径未动 | ① 数据目录 `kensaku.log`：`index gc at open: managed deleted N, failed N; orphan segments deleted N, failed N`（打开时）、`index gc at commit: swept N orphan segment file(s), N failed`（每次 commit 后）、`scan: index gc — deleted N dead segment file(s), N still mapped; swept N orphan file(s), N failed`（crawl 结束）；② 只读采样 `kensaku-notes\watch-index-growth.ps1 -Samples 20 -IntervalSeconds 30`（采 user-data 的 GB / 段数 / live / managed / orphanIds / orphanMB → `logs2\lc24d-growth.txt`）；③ 段级拆解 `kensaku-notes\run-index-stats.ps1`（`--example index_stats` → `logs2\index-stats.log`）；④ 复现探针 `kensaku-notes\probe\gc_probe.rs`、`mmap_probe.rs`（`remove_file` 对仍被 mmap 的文件返回 Ok，见 TRACE §16 根因 2） |
| 旧窗口 `w-3475824` 消失 | **待观** | 原因未定论；窗口 id 每次启动都变，旧 id 不可作为观测对象；数据目录下写 `window.request` = `show` 可唤回 | ① 数据目录 `window.request`（`src-tauri/src/lib.rs::window_request_path`，`KensakuConfig::config_dir().join("window.request")`）；② 同一数据目录 `kensaku.log` 的启动与窗口生命周期行；③ 复现时先 `agent-desktop list-windows --app kensaku` 取本次窗口 id，不沿用旧 id（`RESUME.md`「GUI 取证要点」） |

### LC-27-6 收尾核对

| 项 | 结果 |
| --- | --- |
| 全量 lib（默认 feature） | **649 passed / 0 failed / 14 ignored**，EXIT=0，1m12s（`logs2\full-test-lc27.log`、`full-test-lc27.exit`；LC-26 基线 644，+5 = 4 条 snippet + 1 条 timeout override） |
| 定向 | 8/8 passed，EXIT=0（`logs2\lc27-focused.log`：`orphan_sweep_with_grace_keeps_young_files_and_managed_segments` 1 条 + `snippet_hit_*` 6 条 + `timeout_override_accepts_only_positive_milliseconds` 1 条） |
| orphan 稳定性 | 两轮 `run-lc27-orphan-loop.ps1`：顺序 20/20、4 并发 × 5 轮（另起 4 个 CPU 空转进程）20/20，failures=0（`logs2\lc27-orphan-stability-run1.log`、`lc27-orphan-stability.log`） |
| 夹具 snippet | `mz-超长单行.txt` 343,226 B 单行、`mz` 字节 171,601：snippet 49 字、`snippet_truncated True`、span 17..19、`location {line: 1, column: 57202}`；3 条 Both、5126 B、ascii_only、5 项 CHECK 全 true（`logs2\lc27-fixture-verify-after.txt`、`lc27-fixture-mz.json`） |
| timeout 落库 | `KENSAKU_EXTRACT_TIMEOUT_MS=50` 三次 crawl：retry 1 → retry 2 → **retry 3 `pending 0 retry 3 skip timeout`**；随后两次 crawl `0 queued for extraction`；`report` = `slow.docx 717834 0 3 timeout`（`logs2\lc27-timeout-runs.txt`、`lc27-timeout-run{1..8}.out`） |
| smoke | **18 passed / 0 failed**（`logs2\smoke-lc27.txt`） |
| debug 重编 | `kensaku.exe` 57,417,216 B 11:59:36 `0E33CBE56407756472F853C1380D68EE4E08E47A9C43389CB75E410DC7466D91`；`kensaku-cli.exe` 67,103,744 B 12:01:35 `C6DA29AF54FBF97851B5FEDF5F28DAEF2E0686647709142B3E3BCCCEC038F12F`；`kensaku-daemon.exe` 66,601,984 B 12:01:42 `9CC4AC748C2DDB0E116A7018D49256BEBEBC1CE0A457AFC9CF1D474F85E6D683`（`logs2\build-debug-lc27.exit` GUI=0 CLI=0 5m37s） |
| release 重编（交付） | `kensaku.exe` 42,420,736 B 12:45:22 `6D062F517850558B97B8CFFAC71D3AA00E29619785D67A6F413D71C007F0CE68`（`logs2\build-release-lc27-embed.exit` EXIT=0 20m13s，`--features tauri/custom-protocol`，内嵌 dist）；在此之前无 feature 的 `7E463A1264E625E48FFC2B85BDB86E2FED0DF9BD58EE628BA9736A1825013678`（41,617,920 B 12:19:38，`logs2\build-release-lc27.exit` EXIT=0 17m19s）为 superseded |
| release UIA 冒烟 | PASS（见 §LC-27-4） |
| 注册表 | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 12 个值，无 kensaku 项 |
| 进程 / 端口 | 无 kensaku 进程；无 `python -m http.server`，1420 无监听 |
| 夹具 | `lc27-gui-fixture\data\config.json` 已还原（`name_search_threads 4`）；`lc27-timeout-fixture` 终态 `pending 0 retry 3 skip timeout`；`lc26-json-fixture` 未改动 |

### 回滚

- 代码与台账各一个提交：`git revert <LC-27 代码提交>`（只含 `src-tauri/src/indexer/content.rs`、`src-tauri/src/indexer/extract/mod.rs`）；台账提交（`docs: LC-27 ledger entry`，只含 `LOCAL-CHANGES.md`）单独 revert。两个提交互不依赖。
- 数据层无需回滚：`KENSAKU_EXTRACT_TIMEOUT_MS` 仅运行期读取（不写配置、不落盘），旧代码不识别该环境变量；snippet 改动只影响查询期返回（不重写索引）；`sweep_orphan_segments_as_of` 为内部签名，公开方法 `sweep_orphan_segments_older_than` 行为不变。
- 夹具：`lc27-gui-fixture\data\config.json` 已还原；`lc27-timeout-fixture` 为一次性夹具（`py\lc27_timeout_fixture.py reset <root>` 可重新生成）。
- 二进制：本轮 debug/release 均为重编产物，回滚 = 重编到 revert 后的 HEAD（`build-lc27.ps1 -Target debug`；release 若要内嵌 dist 用 `build-release-lc27-embed.ps1 -Target release`）。

### 重放顺序（补充）

`… → 13ffbbb (LC-25 台账) → 2dae3e9 (LC-26 代码) → 7ccfe12 (LC-26 台账) → <LC-27 代码提交> → LC-27 台账提交（`docs: LC-27 ledger entry`）→ <LC-28 代码提交> → LC-28 台账提交（`docs: LC-28 ledger entry`）`

---

## LC-28 产品化六项：数据目录落正式位、release 分发目录、冷查询归因与优化、Markdown 摘要窗口、使用说明、重建与收尾（提交 `<LC-28 代码提交>`）

### LC-28-1 数据目录产品化与真实数据迁移

- **`KensakuConfig::config_dir()` 解析顺序**（`src-tauri/src/config.rs:622`）：① 环境变量 `KENSAKU_DATA_DIR` 非空、非全空白 → 原样返回（不做存在性与空间检查）；② 便携：`<exe 同目录>\portable` 或 `kensaku.portable` 文件存在 → `<exe 目录>\data`；③ 平台默认 `%APPDATA%\kensaku`（`dirs::config_dir()`）；④ **仅当解析出的目录尚不存在**（全新安装）才做空间判断：系统卷剩余 < `MIN_SYSTEM_FREE_BYTES`（10 GiB）且另有卷剩余 ≥ 10 GiB → `<该卷>\KensakuData`，并 `say!` 一行 `[Kensaku] system drive is short on space; placing data in … instead of …`；否则仍用 `%APPDATA%\kensaku`。已存在目录**永不自动迁移**；剩余 < `TIGHT_DATA_DRIVE_BYTES`（2 GiB）只告警（`warn_if_data_drive_is_tight`）。**结论：本机正式默认位置即 `C:\Users\public\AppData\Roaming\kensaku`，不需要设 `KENSAKU_DATA_DIR`。**
- **迁移**（先确认无 kensaku 进程）：
  `robocopy "E:\My_New\Sampan-Pro\kensaku-notes\user-data" "C:\Users\public\AppData\Roaming\kensaku" /E /COPY:DAT /DCOPY:DAT /IS`
  14 s，833 个文件 / 2,674,556,785 B（`logs2\lc28-migrate-robocopy.log`）；`Get-FileHash` 逐文件 SHA-256 比对 **833/833 一致、0 mismatch、0 extra**（67 s）。关键文件新旧一致：`config.json` `08B3B0D3…`、`metadata.db` `B715BC4E…`、`name-only-state` `67F94AEE…`、`crawl-last.json` `4D0760D4…`、`index\meta.json` `1F097C8A…`、`index\.managed.json` `67963E2C…`。旧目录 `kensaku-notes\user-data` **原样未动**。
- **迁移后校验**（不设 `KENSAKU_DATA_DIR`，debug CLI `state --json`，7.77 s，`logs2\lc28-state-default.json`）：`files=23490 content_docs=20727 dirs=1374 health=ok index_bytes=2668240739 tantivy_bytes=2660155235 metadata_bytes=8085504 semantic_units=0 model_name=none roots=["E:\\考研","D:\\Book","D:\\Magzine"]`；`config.json`：`watched_dirs=E:\study / D:\library / D:\magazines`、`language=zh`、`theme=light`、`app_mode=app`、`close_to_background=true`、`name_search_threads=4`、`han_variants_enabled=true`、`pinyin_search_enabled=true`、`ocr_enabled=false`、`semantic_enabled=false`、`auto_update=false`、`config_version=9`、`max_results=50`。索引与配置全部保留，无需重建。
- **回滚**：① 数据层：`%APPDATA%\kensaku` 是纯副本——改名/删除即可，旧 `user-data` 一直在原位，可直接 `KENSAKU_DATA_DIR=E:\My_New\Sampan-Pro\kensaku-notes\user-data` 或 `robocopy` 反向拷回；② 本轮运行期间（含另一会话 16:13–17:19 的守护进程补扫）对正式目录的写入只有 crawl/索引增量（新增 58 文件、43 有正文），不影响旧目录。
- 说明：GUI 首次向导**不含**数据目录选择（`docs/使用说明.md` §1.3、§9-9 已写明）——改目录的受支持方式只有便携标记或 `KENSAKU_DATA_DIR`。

### LC-28-2 正式发布分发目录与 zip

- 目录 `E:\My_New\Sampan-Pro\kensaku-build\release-dist\kensaku\`：

| 文件 | 大小（B） | SHA-256 |
| --- | --- | --- |
| `kensaku.exe`（release，内嵌 dist，`--features tauri/custom-protocol`） | 42,476,032 | `74B49E59C12FA5A787F03F55233AAA2691814A84D60854FFDFFA315B243904A4` |
| `kensaku-cli.exe`（release） | 32,932,864 | `2CC0F2297C3438E43101D49F18652F938B90F26D63574A75B4FAEF53C0547F86` |
| `kensaku-daemon.exe`（release） | 28,893,696 | `9FC8CA75CF8599F6F29BDBB5C418C2F0B7507A06D02161E2478F7FACDC209D82` |
| `vcruntime140.dll`（14.44.35230.0，x64，app-local） | 124,352 | `EAD410181A785BC821D6C119C0EB2E15300FA150BC721984523C5177785C969A` |
| `README.txt` | 3,459 | `0025EEFC1C42C3D6BA97BC5FEF8A5388021EBAB4CA756950B39CBE94D536FE95` |
| `SHA256SUMS.txt` | 410 | `F3E80F0BF75E3B90B3E83881908B2C329A4D5EF7368724DC9A3C7C2E16505885` |

  注意：LC-27 的 release `kensaku.exe` `6D062F51…CE68`（42,420,736 B）已被本轮重建（含 Markdown 摘要窗口、元数据快照/Trie、daemon 修复）取代；`vcruntime140.dll` 是新增的（见下）。
- **zip**：`E:\My_New\Sampan-Pro\kensaku-build\release-dist\kensaku-1.0.20-win-x64.zip`，40,256,330 B，SHA-256 `F96F5A44A4C07893770F97119845D14C7CBCF3E794A1A4EC3685D7AFB4C4234D`（顶层为 `kensaku\` 目录；解压后按 `SHA256SUMS.txt` 逐文件核对通过）。
- **依赖结论（dumpbin /dependents 实测）**：`kensaku.exe` 只导入 `api-ms-win-crt-*`（Win10/11 自带 UCRT）+ 系统 DLL，**不依赖** `VCRUNTIME140.dll`/`MSVCP140.dll`；**`kensaku-cli.exe` 与 `kensaku-daemon.exe` 导入 `VCRUNTIME140.dll`**（非静态 CRT）。因此分发目录随附工具链同版本 `vcruntime140.dll`（app-local，免安装），`README.txt` 与 `docs/使用说明.md` §1.2 已按文件分别写明；被删/被隔离时安装 VC++ 2015–2022 Redistributable (x64)（`https://aka.ms/vs/17/release/vc_redist.x64.exe`）。WebView2：Win11 自带、Win10 随 Edge，缺时装 Evergreen Runtime（`https://developer.microsoft.com/microsoft-edge/webview2/`）。
- **全新目录冒烟**（`kensaku-notes\lc28-dist-smoke.ps1`，解压到 `kensaku-build\release-dist-test\kensaku`，`PATH=C:\Windows\System32`，清除 `KENSAKU_*` 环境变量；`logs2\lc28-dist-smoke.txt`）：

| 步骤 | 结果 |
| --- | --- |
| `kensaku-cli.exe --help` | exit 0，501 ms（冷 exe），516 B，USAGE 正常 |
| `kensaku-cli.exe state --json` | exit 0，275 ms；`files=23545 content_docs=20767 dirs=1377 health=ok`，`roots=["E:\\考研","D:\\Book","D:\\Magzine"]`；python `json.load` 通过 |
| `kensaku-cli.exe search 报告 --json --limit 10` | exit 0，364 ms；`total=81 returned=10`、`ascii_only=True`、top `报告称中国竞争力整体略强于印度 与日本相差远.md`、snippet 52 字；python `json.load` 通过 |
| `kensaku-cli.exe search 报告 --limit 10`（文本） | exit 0，328 ms，6 行以上制表输出，首条同上 |
| GUI `kensaku.exe` | 进程 13628，窗口 `Kensaku`（hwnd 3410066），responding=True，WS ≈ 59 MB；`kensaku.log` 出现 `scan: walk …`；`Stop-Process` 后无残留进程；随后 `state --json` 仍 `health=ok` |

### LC-28-3 冷查询 2.8–3.0 s 归因与优化（release CLI 单次 < 1 s 达成）

- **基线**：debug CLI `search 报告` 单次 2.8–3.0 s（三次一致，用户实机）；release 未优化：wall 1036 / 978 / 888 ms（in-process 951 / 898 / 806 ms；`logs2\lc28-cold-query-release-v2.txt`）。细分后定位到两处元数据全量重建：`metadata.db (load)` 328–491 ms（`db.load_all()` + arena/path_index，`PathIndex` 从容量 16 起 12 次 grow，每次对存量条目重建路径）与 `q: parse + entries` 261–385 ms（`entries_snapshot()` 每进程首次 materialize 24 864 条 + **无条件** `get_directory_trie()` 建整库目录树）。Tantivy 打开仅 23–53 ms，查询/摘要合计 120–230 ms，SQLite 打开（DDL/PRAGMA）< 100 ms。
- **改动**：
  1. `indexer/metadata.rs::load_from_db`：pass3 之前 `PathIndex::with_capacity(len*2).max(16)` 预留（免 grow）；收尾把刚从 DB 读出的 `entries` 归一 name（`path.file_name()` else 全路径，与 `materialize` 同义）后写入 `cached_entries = Some((generation, Arc::new(snapshot)))`，首查不再 materialize。`clear()` 仍清空（既有测试 `clear_drops_the_cached_entry_snapshot` 通过）；新增单测 `seeded_snapshot_matches_the_materialized_arena`（`with_db` 重开库后快照与 `materialize(i)` 逐字段逐一相等，含嵌套目录）。
  2. `search/mod.rs::search_response_with_snippets`：`needs_trie = query_needs_trie(effective_query)` 提前，仅 `needs_trie` 为真才 `get_directory_trie()`；`parse_query(…, trie.as_deref(), …)`；scope 解析块改为 `trie.as_deref().filter(|_| !parsed.scopes.is_empty())`（scope 只由 trie 产生）。
  3. `daemon.rs::request`：**Windows 命名管道不支持 I/O 超时**（`interprocess::local_socket` 的 `set_recv_timeout` 返回 `Unsupported`），旧代码 `?` 直接失败 → Windows 上客户端每次在发请求前就放弃，守护进程路径**从未生效**（一切静默回退本地打开）。改为 `let _ = stream.set_recv_timeout(...)`（超时仅作提示，Unix 仍生效）。
  4. `cli.rs`：`run_search` / `run_state` 在 `open_index()` 之前先试 `daemon::request("search" / "index_state", …)`，成功则直接进入抽出的 `emit_search_response` / `emit_state`（不再白开本地索引），失败回落原有本地只读路径；`KENSAKU_NO_DAEMON` 语义由 `daemon::request` 内部处理。新增 `KENSAKU_CLI_TIMING` 门控的 `PhaseTimer`（`agent/mod.rs`，pub(crate)；`[timing] <label> <ms>` 打到 stderr，stdout 不受影响），埋点：`HeadlessIndex::open_at`（read config / apply config / metadata.db sqlite / metadata.db load / model registry / semantic units / tantivy index）、`search_response_with_snippets`（parse + entries / name tier / bm25 / semantic+fuse+sort / snippets）、`cli.rs`（parse args / daemon probe / daemon search|state / open index total / query+snippets / render json / write stdout / total）。
- **优化后实测**（release CLI，`%APPDATA%\kensaku`，`KENSAKU_NO_DAEMON=1`；`logs2\lc28-cold-query-release-final.txt`，23 545 文件）：wall **800 / 618 / 652 ms**（中位 652；in-process total 687.4 / 533.4 / 538.1 ms）。分段（#2 那次）：parse args 0.1、daemon probe 18.9、read config 1.7、apply config 20.3、metadata.db (sqlite) 95.7、**metadata.db (load) 166.4**、model registry 12.3、semantic units 13.1、tantivy 23.4、**open index (total) 370.6**、q: parse + entries **22.6**、name tier 24.4、bm25 30.6、semantic+fuse+sort 10.2、snippets 16.6、**query + snippets 122.8**、render json 9.3、write stdout 5.7 ms；`--help` 进程启动基线 704（链接后首次）/ 67 / 69 ms。与优化前对比：`metadata.db (load)` 328–491 → 166–231 ms；`q: parse + entries` 261–385 → 22.6–31.2 ms；`open index (total)` 440–620 → 351–413 ms；`query + snippets` 510–550 → 123–233 ms。Python `json.load` 通过：`total=81 returned=10 ascii_only=True top=报告称中国竞争力整体略强于印度 与日本相差远.md snippet_len=52`。
- **有守护进程（已运行的 `kensaku-daemon.exe` 空闲，23545 文件；`logs2\lc28-cold-query-daemon-final.txt`）**：`search 报告 --json --limit 10` wall 1415 / **329 / 330 ms**（`daemon search` 1191.5 首查（守护进程补扫后 entries 快照失效）/ 138.7 / 161.4 ms，render 14–17 ms，write 18–23 ms，**无 `open index` 段**）；`state --json` wall 227 / **196 / 193 ms**（`daemon state` 83.1 / 71.0 / 39.9 ms）。修复前同一守护进程下探测恒失败（`daemon probe` 12–32 ms 即回落本地打开，`logs2\lc28-cold-query-daemon-idle.txt` 即此现象）。
- 诊断脚本：`kensaku-notes\lc28-cold-query.ps1`、`py\lc28_sqlite_probe.py`（证实 open_at 的 DDL/PRAGMA/ALTER 合计 < 20 ms，`SELECT … FROM nodes` 24 864 行 fetchall 163.6 ms）。
- 结论：release CLI 单次冷查询 **< 1 s 达成**（最坏 800 ms、中位 652 ms）；剩余成本为新进程加载元数据（166–231 ms）+ 打开 Tantivy（23–53 ms）+ 查询/摘要（123–233 ms）；再降一个数量级需常驻 daemon（≈0.33 s 墙钟）。

### LC-28-4 `.md` / `.markdown` 摘要复用 64 KiB 后字节偏移窗口

- **改动**（`src-tauri/src/indexer/content.rs`）：LC-27-1 的 `snippet_hit_at_offset` / `snippet_hit_past_head` 增加 `markdown: bool` 参数，`.md` / `.markdown` 的 `ContentMatch` 分支不再走 `extract_text(path, SNIPPET_READ_LIMIT)` 的 64 KiB 头窗，而是与纯文本共用「流式扫描到命中字节偏移 → 只读命中前后各 2 KiB → `hit_from_text_at`」窗口，再经既有 `markdown_plain_text` 清理（去链接 URL、去代码围栏标记）；位置仍按原始文件字节偏移换算 1-based 行/列。
- **单测**（`indexer::content::tests`，新增 3 条 + helper `write_temp_md`）：`snippet_hit_finds_markdown_match_past_the_64kib_head`（>64 KiB 的 Markdown，命中在头窗之外且同行带链接目标：窗口找到命中、清理掉链接 URL、两侧裁剪带 `...`）、`snippet_hit_handles_markdown_crlf_and_chinese_past_64kib`（CRLF + 中文、命中在 64 KiB 之后的后续行：CRLF 被压平、行列按原始文件计、无 U+FFFD）、`snippet_hit_returns_none_for_a_markdown_term_absent_past_the_head`；连同既有 `markdown_snippets_share_indexed_text_cleanup`（摘要与索引文本清理一致）定向 9/9 + 1/1 通过（`logs2\lc28-focused.log`，EXIT=0；首跑时 `snippet_hit_finds_markdown_match_past_the_64kib_head` 因夹具在命中后只写一行、窗口到文件尾无尾省略号而断言失败，已在命中行后补 40 行 filler 修正夹具）。
- **夹具**（`kensaku-notes\lc28-md-fixture`，生成/校验脚本 `py\lc28_md_fixture.py build|verify <cli> <out.json>`；`md-past-64k.md` 75,027 B 命中在第 887 行 52 列、`md-crlf-cn.markdown` 72,744 B CRLF 中文命中在第 1025 行 7 列、`md-head.md` 79 B、`md-term-in-head-only.md` 72,922 B、`md-absent.md` 72,900 B）：
  - before（LC-27 debug CLI，无本改动，`logs2\lc28-md-fixture-before-debug.json`）：两个 64 KiB 后的命中**无 snippet / 无 location**（FAIL），头部命中 PASS；
  - after（本轮 release CLI，`logs2\lc28-md-fixture-after-release.json`）：**17/17 CHECK true，RESULT PASS**——`md-past-64k` snippet `...## 结论 正文 参考链接 里出现 zqxmd 一词。 这是一段用于填充的中文正文，用来把命中推到...`、location `{line: 887, column: 52}`、无链接 URL / 无围栏 / 无裸换行 / truncated；`md-crlf-cn.markdown` snippet `...推到 64 KiB 之后。  第二段中文 zqxmd 内容  结尾`、location `{line: 1025, column: 7}`、无 U+FFFD；头部两个文件保持有 snippet。

### LC-28-5 用户文档 `docs/使用说明.md`

- 新增 `docs/使用说明.md`（32,819 B，新文件而非改上游文档）：§1 安装（§1.1 分发目录、§1.2 运行依赖 WebView2 / `vcruntime140.dll`、§1.3 数据目录正式默认位置与迁移/回滚）→ §2 首次启动向导 → §3 搜索语法（基本用法 / 过滤语法 / 自然语言与别名 / 命令与范围 / 快捷键）→ §4 简繁互查与拼音 → §5 排除目录与默认不索引 → §6 性能与内存（体量 / 后台索引节奏 / 内存 / §6.4 CLI 冷查询与 daemon，含真实 `[timing]` 示例和 Windows 管道超时修复说明 / 磁盘空间）→ §7 设置页说明 → §8 自动更新、OCR 与语义模型（含智能体接入）→ §9 已知限制 → §10 实测记录（目录与数据 / 子目录 / 冷查询）→ §11 版本号与 tag 建议。三语界面文案未改（本轮无前端源码改动，dist 沿用 LC-27 的 10:37 构建物）。
- 文中数值均来自本轮实测或源码核对：解码预算默认 512 MiB 取 `src-tauri/src/util/budget.rs` 的 `DEFAULT_DECODE_BUDGET_BYTES = 512 * 1024 * 1024`；**发现 `docs/CONFIG.md` 里写的 768 MiB 是上游过时值**，本轮不改上游文档，使用说明按源码值写并在 §10/本节记录差异。
- 版本号与 tag 建议（§11）：不改版本号（crate / tauri.conf 1.0.20、`cli/Cargo.toml` 1.0.5、identifier `com.gochi.kensaku`，仓库无 tag）；在本轮台账提交上打本地 annotated tag `sampan-v1.0.20-r28`（不 push）；下次对外发版再升 1.0.21 / 1.0.6 并用 `v1.0.21`。

### LC-28-6 收尾核对

| 项 | 结果 |
| --- | --- |
| 全量 lib（默认 feature，最终 HEAD） | **653 passed / 0 failed / 14 ignored**（合计 667），EXIT=0，2m29s（`logs2\full-test-lc28.log`、`full-test-lc28.exit`；LC-27 基线 649，+4 = 3 条 Markdown snippet + 1 条 `seeded_snapshot_matches_the_materialized_arena`） |
| 定向测试 | Markdown snippet 9/9 + `markdown_snippets_share_indexed_text_cleanup` 1/1（`logs2\lc28-focused.log` 首跑，后两次运行覆盖了同一日志文件）；metadata 快照 3/3：`seeded_snapshot_matches_the_materialized_arena`、`clear_drops_the_cached_entry_snapshot`、`cached_entries_follow_the_store_generation`（当前 `logs2\lc28-focused.log` 即此 3 条，EXIT=0，4m14s） |
| smoke | **18 passed / 0 failed**，EXIT=0，18 s（`logs2\smoke-lc28.log`、`smoke-lc28.exit`；debug 二进制，隔离 `smoke\data`；realtime 阶段 CLI→daemon 现真正走管道转发） |
| debug 重编 | `kensaku.exe`、`kensaku-cli.exe`、`kensaku-daemon.exe`（`logs2\build-debug-lc28.exit` GUI=0 CLI=0 6m58s；`kensaku-build\target-msvc\debug\`，表见 `logs2\lc28-binaries.txt`） |
| release 重编 | CLI/daemon：`logs2\build-cli-release-lc28.exit` EXIT=0 33m53s（JOBS=4，含全部本轮改动）；GUI 内嵌 dist：`logs2\build-release-lc28-embed.exit` EXIT=0 17m41s（`--features tauri/custom-protocol`）——产物见 §LC-28-2 与 `logs2\lc28-binaries.txt` |
| 分发目录 / zip | 见 §LC-28-2；全新目录（PATH 仅 System32）冒烟全过，`logs2\lc28-dist-smoke.txt` |
| 数据目录 | `%APPDATA%\kensaku` 运行正常；收尾时无 kensaku 进程、无守护进程残留文件 |
| 夹具 | `lc28-md-fixture\data` 为本轮一次性夹具；`lc27-*`、`smoke\data` 未改动语义 |

### 回滚

- 代码与台账各一个提交：`git revert <LC-28 代码提交>`（只含 `src-tauri/src/agent/mod.rs`、`cli.rs`、`daemon.rs`、`indexer/content.rs`、`indexer/metadata.rs`、`search/mod.rs`）；台账提交（`docs: LC-28 ledger entry`，只含 `docs/使用说明.md`、`LOCAL-CHANGES.md`）单独 revert。两个提交互不依赖。
- 数据层：查询期改动（Markdown 摘要、条目快照预填、Trie 懒构建、CLI 计时/转发、管道超时）**不重写索引**，revert 后旧二进制可直接读同一份数据目录；`cached_entries` 预填与 `clear()` 失效语义由单测覆盖。运行时行为变化仅两点：① CLI `search`/`state` 在守护进程运行时改为转发给它（不再本地只读打开；`KENSAKU_NO_DAEMON=1` 可关）；② `daemon.rs` 的管道超时在 Windows 不再报 `Unsupported`，CLI/MCP/agent 的守护进程探测开始生效。`config_dir()` 本轮**未改**（无需数据回滚）；要撤销数据迁移见 §LC-28-1 回滚。
- 二进制：回滚 = revert 后重编（`build-lc28.ps1 -Target debug`；release 用 `build-cli-release-lc28.ps1` 与 `build-release-lc28-embed.ps1 -Target release`），或直接用 LC-27 的 `6D062F51…CE68`（GUI）与 LC-27 的 cli/daemon。
- 分发 zip：`kensaku-build\release-dist\` 整目录可删，重新构建即可重生。

### 重放顺序（补充）

`… → 95d1389 (LC-27 台账) → <LC-28 代码提交> → LC-28 台账提交（`docs: LC-28 ledger entry`）`；本轮提交**未 push**。

---

## LC-30 收尾七项：同步上游（`2217a30..ded8d14`）、Windows 上 GUI 改走守护进程、部署脚本入包、重建与分发（提交 `<LC-30 代码提交>`）

上游 `yjid/kensaku` 在分叉点 `2217a305` 之后新增 4 个提交，本轮全部并入 `sampan/pro`（`git merge --no-ff upstream/master`，无冲突）：

| 上游提交 | 内容 | 对本分支的影响 |
| --- | --- | --- |
| `fa84963` | `lopdf` 0.47 → 0.48 | 只动 `Cargo.lock`/`Cargo.toml`，PDF 提取行为未变 |
| `e228583` | `rusqlite` 0.43 → 0.44 | 元数据库 API 兼容，`cargo check` 通过 |
| `9d3b8b7` | `windows` 0.62.2 → 0.101.0 | 大幅跳版；本分支没有直接使用该 crate 的类型，编译通过 |
| `ded8d14` | 安全修复 #282：agent scope 在所有传输层生效、`open_file` 只开索引内文件、daemon/HTTP token 改用 OS CSPRNG（64 hex，旧 pid/时间戳 token 载入时轮换） | **行为变化**：daemon `search` RPC 与 HTTP `/search` 会把 `agent_scoped_roots` 组合进查询并后置过滤；token 格式变了，新旧二进制不能混跑（升级必须同时换 cli/daemon/GUI） |

本分支自己的两项改动：

1. **Windows 上 GUI 不再自己建索引，改走守护进程**（`src-tauri/src/daemon.rs`、`lib.rs`）：去掉 `daemon_available` 的 `#[cfg(not(unix))] = false`，`DaemonClient::ensure()`、`daemon_spawn_allowed*()`、`daemon_binary_path()` 不再受 `cfg(unix)` 限制；Windows 上按 `kensaku-daemon.exe` 找同级目录 → `PATH` → 构建产物，`CommandExt::creation_flags(CREATE_NO_WINDOW)` 避免黑框，就绪等待放宽到 10 s（200×50 ms）。效果：GUI 与 CLI/MCP 共用同一个索引写入者，二者不再各持一个索引器。
2. 部署脚本与可复现打包：`packaging/install-kensaku.ps1`（快捷方式 + `HKCU\...\Run\Kensaku Daemon` → `wscript start-kensaku-daemon.vbs`，窗口样式 0；`-NoAutostart`/`-NoShortcut`/`-Uninstall`）、`packaging/package-kensaku.ps1`（组包 + 重算 `SHA256SUMS.txt`）、`packaging/README-dist.txt`。

### 验证

| 项 | 结果 |
| --- | --- |
| 类型检查 | `cargo check --manifest-path src-tauri\Cargo.toml` EXIT=0（5m54s，`logs2\check-lc30.log`）；`cli\Cargo.toml` EXIT=0（3m45s，`logs2\check-cli-lc30.log`） |
| 构建 | `build-lc30-release.ps1`：GUI `--features tauri/custom-protocol` EXIT=0 / 29m03s（`logs2\build-lc30-gui.exit`），cli + daemon EXIT=0 / 29m09s（`logs2\build-lc30-cli.exit`） |
| 产物 | `kensaku.exe` 42,468,864 B、`kensaku-cli.exe` 32,955,904 B、`kensaku-daemon.exe` 28,931,072 B；dist zip 40,300,890 B，SHA-256 `E87B9F57ECC78B0C32FF473F65CF9BCB0E1FBED39009AD6602386AABD7883B60` |
| 安装 | 装到 `E:\app\Kensaku`，跑 `install-kensaku.ps1`：快捷方式指向该目录、`HKCU\...\Run\Kensaku Daemon` → `wscript "E:\app\Kensaku\start-kensaku-daemon.vbs"`，`state --json` 报 `health=ok`，`daemon.token` 为 64 字符新格式 |
| 查询 | 升级后 CLI 走 daemon：`报告` 237 / 139 / 189 ms 三次均有命中；关掉 GUI 后再查 `资本论` 545 ms 仍有命中 |
| GUI 接守护进程 | 新版 GUI 启动后 `kensaku.log` 只多出 `starting kensaku 1.0.20` + `config loaded` 两行，**没有**新的 `scan: walk` —— 说明它没有自建索引器；此时进程里只有 daemon 持有索引（GUI 48 MB，daemon 空闲 trim 到 9–10 MB）；`Stop-Process kensaku` 后 daemon 存活、CLI 照常服务 |

### 回滚

- 上游合并：`git reset --hard <merge 前的 backup/pre-upstream-20261221>`（或 `git revert -m 1 <merge 提交>`）。
- 两项本地改动各自独立：`git revert <LC-30 代码提交>` 会把 GUI 恢复成「Windows 自建索引」的行为（`ensure()` 回到 `cfg(unix)`）；部署脚本目录 `packaging/` 可整目录删除，只影响分发，不影响运行。
- 二进制：回滚 = 用 LC-27/LC-28 的 `target-msvc\release\` 产物覆盖，或重编 `build-release-lc28-embed.ps1` + `build-cli-release-lc28.ps1`。
- 注意：因为 token 格式变了，回滚必须三件一起换（GUI / cli / daemon），否则 CLI 连不上 daemon、退回本地只读打开。

---

## LC-31 首次跑通全量单测（提交 `<LC-31 代码提交>`）

此前从未跑过单测（LC-30 那轮 `cargo test --lib daemon::` 被工具超时杀掉，没有结果）。本轮用 release profile 复用已构建的产物，脚本 `kensaku-notes\run-lc31-tests.ps1`，分两段跑：先 cli workspace 再 src-tauri lib。

| 段 | 结果 |
| --- | --- |
| cli / daemon 单测 | 编译 EXIT=0（5m50s）；**`running 0 tests`** —— CLI 和 daemon 两个 crate 里一条单测都没有，守护进程的协议、token、scope 逻辑全靠 src-tauri 那边的测试和实机验证兜着 |
| src-tauri lib 单测 | 首次：671 个，655 过 / 2 失败 / 14 忽略；修完两处后：**657 过 / 0 失败 / 14 忽略**，12.46s |
| 忽略的 14 个 | 全是有前置条件的重型测试（真模型 `KENSAKU_MODEL_DIR`、OCR 包 `KENSAKU_OCR_PACK_DIR`、1M 结果 facet 基准、latency 报表），不是被藏起来的失败 |

首次失败的两条，性质不同，都已定位：

1. `agent::mcp::tests::index_state_separates_units_model_from_active_model` —— **环境依赖，不是代码 bug**。`HeadlessIndex::state()` 会先试 `daemon::request("index_state")`，本机 daemon 正在跑，于是测试读到的是用户的真实索引（`semantic_units=0`、`model_id=null`），不是 fixture。停掉 daemon 后该测试立即通过。处理：测试统一用 `KENSAKU_NO_DAEMON=1` 跑（`daemon::request` 见到该变量直接返回 Err），已写进 `run-lc31-tests.ps1`；CI 上本来没有 daemon，不受影响。
2. `agent::scope_tests::scope_query_validates_and_composes_configured_roots` —— **上游的 Windows 可移植性 bug**（`ded8d14` 引入）。`compose_query_scoped` 会把路径里的 `\` 转义成 `\\`（查询词法要求），但断言拿未转义的 `root_string` 去比对，只有在 POSIX 路径下才成立。修法：断言改成 `escape_query_value(&root_string)`，只动测试，不动实现。

### 回滚

- 两个测试修复都是独立的：`git revert <LC-31 代码提交>` 即可；不涉及二进制，不需要重编发布包（`cargo test` 与 release 产物无耦合）。

---

## LC-32 守护进程协议级单测：把 `handle_client` 里的分派逻辑拆成可测的 `dispatch()`（提交 `<LC-32 代码提交>`）

LC-31 跑出的事实是：cli / daemon 两个 crate **一条单测都没有**（`running 0 tests`），而 daemon 恰恰是风险最高的部分——它独占索引写权、管 token、管 IPC 协议、管 agent 作用域。守护进程的行为此前只靠实机验证兜着，任何一次改动都要人工重放，无法回归。

### 做法

把 `cli/src/bin/kensaku-daemon.rs` 里 `handle_client` 的请求处理抽成一个纯函数：

```rust
enum Dispatched { Reply(serde_json::Value), Shutdown }
fn dispatch(line: &str, token: &str, manager: &IndexerManager) -> Option<Dispatched>
```

- 空行返回 `None`（不回包）。
- `shutdown` 不再在函数内部 `process::exit`，而是上抛 `Dispatched::Shutdown`，由 `handle_client` 执行 `cleanup_paths()` + `exit(0)`——这样测试进程不会被杀掉。
- `save_config` 的解析失败分支由 `continue` 改为 `return Some(Reply(...))`，与其它错误路径同形。

测试放在同文件尾部 `#[cfg(test)] mod tests`，用 `IndexerManager::new_readonly` 构造（避免 tantivy 写锁），`KENSAKU_DATA_DIR` 通过 `OnceLock` 只设一次指向临时目录（`cli` crate 是 `edition = "2024"`，`std::env::set_var` 需要 `unsafe` 块）。

### 11 条用例覆盖的协议面

| 用例 | 断言 |
| --- | --- |
| `blank_lines_produce_no_reply` | 空行 → `None` |
| `malformed_json_is_a_parse_error` | 非法 JSON → `-32700` |
| `missing_or_wrong_token_is_rejected` | 缺 token / 错 token → `-32001` |
| `version_mismatch_is_reported_separately_from_a_bad_token` | 协议版本不符 → `-32002`（与 token 错区分开） |
| `ping_replies_with_the_protocol_version` | `ping` 回 `protocol_version` |
| `unknown_methods_are_reported` | 未知方法报 `unknown method` |
| `search_rejects_an_include_outside_the_agent_scope` | `search` 的 `in:` 越界 → `outside the configured agent scope` |
| `read_snippet_refuses_paths_outside_the_scope` | `read_snippet` 越界 → 拒绝 |
| `read_snippet_refuses_files_that_are_not_indexed` | 未索引文件 → `not part of the index` |
| `contains_path_reports_unindexed_files_as_false` | 未索引文件 → `false`（不报错） |
| `shutdown_is_surfaced_instead_of_exiting_the_test_process` | `shutdown` 上抛 `Dispatched::Shutdown` |

### 结果与部署验证

| 项 | 证据 |
| --- | --- |
| 编译 | `cargo test --release --bin kensaku-daemon`，23m22s（改了 cli crate，连带重编 src-tauri 依赖） |
| 测试 | **11 passed / 0 failed / 0 ignored，0.11s**（`kensaku-notes\logs2\test-lc32-daemon.log`） |
| 重编守护进程 | `kensaku-daemon.exe` 28,906,496 B（旧 28,931,072 B），SHA-256 `5498F9C9E11901544E2FBDEDD321FD2245CE8D89EC9B81830F9EE8F5C4AFACA3`，编译 9m43s |
| 覆盖安装 | 停旧进程 → 覆盖 `E:\app\Kensaku\kensaku-daemon.exe` → `wscript start-kensaku-daemon.vbs` 重启，新 pid 14792，`state --json` 报 `health=ok` |
| 实机查询 | `kensaku-cli search 资本论 --limit 3` 337 ms，返回 3 条命中（含 `D:\library\money\_一手\…\资本论.md`） |
| 启动扫描 | 日志 `scan: walk finished with 24929 entries in 22.9s` → `crawl finished — 24929 files (0 with full text) in 23.4s`，`is_indexing=false`、`phase=idle` |

### 回滚

- 代码：`git revert <LC-32 代码提交>`——`dispatch()` 是纯抽取，revert 后 `handle_client` 恢复内联逻辑，行为等价。
- 二进制：回滚必须**三件一起换**（GUI / cli / daemon）。只用旧 daemon 配新 cli 不会崩（协议未变），但失去了本轮 11 条用例所保护的行为回归。
- 数据层无需回滚：本轮不碰索引格式、token 格式、配置项。

### 待办（本轮未做）

- `cli/src/main.rs`（CLI 客户端）仍无单测。

### 重新出包

LC-30 那个 zip 里的 daemon 是本轮之前的版本，因此按 `packaging\package-kensaku.ps1` 重打了一次，包内 daemon 已换成本轮产物：

| 项 | 值 |
| --- | --- |
| 文件 | `kensaku-1.0.20-win-x64.zip` |
| 大小 | 40,300,285 B（旧 40,300,890 B） |
| SHA-256 | `D7810817DA19F8AFA7CEA31B9538E7AAE301CA35EF350C3F657CF43D555C67B2` |

GUI / cli 两个 exe 的源码自 LC-30 未变，直接复用 LC-30 的 release 产物；只有 daemon 是重编的。

---

## LC-33 补齐「可卸载」：应用列表条目 + 卸载快捷方式（提交 `<LC-33 提交>`）

对外的三个硬缺口里，本轮能自己闭环的是第二个：**没有安装器／开始菜单卸载入口**。原来的 `install-kensaku.ps1` 只放快捷方式和自启，卸载要靠读文档再手敲 `-Uninstall`，普通用户在系统里根本看不到这个软件。

### 改动（只动 `packaging\`，不碰程序代码）

| 文件 | 改动 |
| --- | --- |
| `packaging\install-kensaku.ps1` | 安装时写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Kensaku`（DisplayName / DisplayVersion / Publisher / InstallLocation / DisplayIcon / UninstallString / QuietUninstallString / InstallDate / EstimatedSize / NoModify=1 / NoRepair=1）；开始菜单加「卸载 Kensaku」快捷方式（TargetPath=`powershell.exe`，参数带 `-Uninstall`）；`-Uninstall` 分支同步删掉 ARP 键与卸载快捷方式；新增 `-Version` 参数覆盖显示版本 |
| `packaging\README-dist.txt` | 安装节写清三处可见入口（桌面 / 开始菜单 / 设置-应用），并说明卸载只清入口、索引与配置保留 |
| `docs\使用说明.md` | §1.1 组件表与 §1.1.1 从「做三件事」改为「做四件事」，补 `-Version` 用法 |

### 实测（本机 `E:\app\Kensaku`，2026-12-21 22:4x）

| 步骤 | 结果 |
| --- | --- |
| 安装 | 输出「已创建卸载快捷方式」「已在「设置 → 应用」注册 Kensaku 1.0.20」，`state --json` 报 `health=ok` |
| 注册表核验 | `DisplayName=Kensaku`、`DisplayVersion=1.0.20`、`Publisher=HolyMelody`、`InstallLocation=E:\app\Kensaku`、`UninstallString=powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "E:\app\Kensaku\install-kensaku.ps1" -Uninstall`、`EstimatedSize=101887`（KB，三个 exe 合计）、`NoModify=1` |
| 快捷方式核验 | 桌面 `Kensaku.lnk` 826 B；开始菜单 `Kensaku\卸载 Kensaku.lnk` 1404 B |
| 卸载 | 逐条删掉两个 Kensaku 快捷方式、卸载快捷方式、`Run\Kensaku Daemon`、ARP 键、`start-kensaku-daemon.vbs`，并停掉守护进程；随后复查五项全部为 `False` |
| 重装 | 五项全部重建，守护进程新 pid 21036，`health=ok` |
| 重出包 | zip 40,301,422 B，SHA-256 `8D09BDCB0C4D142016CF83007DD45F27CBF3A6D47B3B165EC5D09089A1B172FF`（supersedes LC-32 的 `D7810817…C67B2`）；包内 `SHA256SUMS.txt`：`kensaku.exe` `58dbfb46…c3617`、`kensaku-cli.exe` `262eca11…0ba3a`、`kensaku-daemon.exe` `5498f9c9…faca3`、`install-kensaku.ps1` `6e066b19…7b852` |

### 回滚

- `git revert <LC-33 提交>`；脚本回退后重跑一次安装即可把 ARP 条目与卸载快捷方式从系统里清掉（或直接跑 `install-kensaku.ps1 -Uninstall` 再回退脚本）。
- 不涉及二进制、索引格式、协议：程序和数据层无需回滚。

### 仍未解决（诚实记录）

- **代码签名**：没有证书，首次运行必遇 SmartScreen「未知发布者」，部分环境下 Defender 会拦。这是三个缺口里唯一必须花钱的。
- **CI 出包**：仓库里没有 workflow，出包仍是本地手工 `package-kensaku.ps1`。上游有 `feat/auto-install-updates`、`feat/scoop-install` 两条分支可以跟进，但都需要先有自己的构建流水线才有意义。

---

## 不做的事（明确记录，避免以后重复讨论）

| 方案 | 为什么不做 |
| --- | --- |
| 索引侧简繁折叠 | 实测 CJK 索引膨胀 9.73×（`docs/BENCHMARKS.md:223`），收益不抵体积 |
| 拼音写进 `FileEntry` | 会让每个条目变宽、索引变大；懒加载附加表已经够快，索引变了自动重建 |
| 改 `finalize_score` 权重来「顺带」输出证据 | 会动排序语义；证据字段一律只读附带 |
| 名字倒排 / trigram 大改 | 属于索引大结构改造，违反本次「小改动栈」口径 |
| 账本塞进搜索/索引模块 | 账本是 AI 侧状态，与检索无关，独立模块 + 只挂 MCP 工具 |