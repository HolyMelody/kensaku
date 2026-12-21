# Kensaku for AI agents

Kensaku exposes its index to external agents. It is **read-only by default,
local-only, and shares the same index as the desktop app** — no API keys and no
outbound network. An opt-in `reindex` tool is the only write action.

Two surfaces, one binary:

- **MCP** over stdio — for Claude Code, Cursor, and any MCP client.
- **CLI** — for shell-capable agents and one-off queries.

Both use the same index as the desktop app: `~/.config/kensaku` on Linux,
`%APPDATA%\kensaku` on Windows, and `~/Library/Application Support/kensaku` on
macOS. The MCP server pings the daemon and forwards searches/state to it when
available; with no daemon it opens the index read-only and loads
metadata/vectors once per session. On macOS the desktop app does not spawn a
daemon (it keeps protected-folder reads in the process that holds the TCC grant),
but it will use one if it is already running.

---

## MCP setup

Use the absolute path if `kensaku-cli` is not on your `PATH`.

```json
{
  "mcpServers": {
    "kensaku": { "command": "kensaku-cli", "args": ["mcp"] }
  }
}
```

Protocol: JSON-RPC 2.0, newline-delimited, over stdin/stdout. Only protocol
messages are written to stdout; logs go to stderr.

### Tools

#### `search`

```json
{
  "query": "docker compose error",
  "limit": 10,
  "mode": "ranked",
  "path": "~/Projects",
  "ext": "rs",
  "modified_after": "7d"
}
```

| field | type | notes |
|---|---|---|
| `query` | string, required | full query language: `type:`, `ext:`, `in:`, `modified:`, `size:`, `re:"..."`, `-negation` |
| `page_size` | 1–50, default 10 | results per page (`limit` remains a deprecated alias) |
| `cursor` | string | opaque `next_cursor` from the previous page |
| `mode` | `ranked` \| `exhaustive` | ranked for relevance; exhaustive for completeness (path-sorted, cap 10k) |
| `path` | string | becomes `in:"<path>"` |
| `ext` | string | becomes `ext:<ext>` |
| `modified_after` | string | lookback window, becomes `modified:<window>` (e.g. `7d`, `30d`, `1h`) |

Returns JSON in `content[0].text`:

```json
{
  "results": [
    { "path": "...", "score": 0.91, "snippet": "...", "match_type": "Both",
      "size": 1024, "modified": 1761400000,
      "score_breakdown": { "rrf_raw": 0.05, "rrf_norm": 1.0, "name_exact_bonus": 0.2,
        "name_prefix_bonus": 0.0, "recency_bonus": 0.09, "frecency_bonus": 0.0,
        "depth_penalty": -0.01, "final_score": 1.28 },
      "match_spans": [ { "field": "filename", "unit": "char", "start": 0, "end": 7,
        "source": "name" } ],
      "location": { "line": 2, "column": 6, "page": 2, "marker": "--- Page 2 ---" } }
  ],
  "total": 12,
  "mode": "ranked",
  "returned": 10,
  "page_size": 10,
  "next_cursor": "k1-a",
  "has_more": true,
  "token_budget": 1500,
  "as_of": 1761400000
}
```

Snippets are capped at 100 characters and flagged with `snippet_truncated`.
`match_type` is `FileName`, `Content`, `ContentFolded`, `Semantic`, or `Both`.
Evidence fields: `score_breakdown` decomposes the score (RRF normalized, name
bonuses, recency/frecency, depth penalty); `match_spans` lists matched substrings
per field (`filename` / `path` / `snippet` / `content`) as half-open char offsets;
`location` gives the 1-based line/column and, for PDFs/slides, the page number and
marker. Use `next_cursor` until `has_more` is false. Offsets are capped at 10,000;
a page at the cap reports `cursor_limit_reached: true` instead of materialising
more.

#### `read_snippet`

```json
{ "path": "/abs/file.rs", "query": "timeout", "max_tokens": 256 }
```

`max_tokens` is 32–1024 (default 256). Returns `{ path, line_start,
line_end, text, truncated, token_budget }`. Text is capped at
`max_tokens × 4` characters and centered on the first match. Never returns a
whole large file.

#### `health_check`

No arguments. Returns `{ ok, daemon, db, index, model, model_real,
protocol_version, watcher_ok, files, content_docs, semantic_units, phase,
is_indexing, paused, error, as_of }`. An unhealthy index returns `ok: false`
with a reason, not a tool error.

#### `index_state`

No arguments. Returns:

```json
{ "files": 1204553, "dirs": 84210, "content_docs": 186420, "semantic_units": 402118,
  "index_bytes": 759000000, "model_id": 2, "active_model_id": 2,
  "model_name": "potion-base-8M", "roots": ["/home/you"], "as_of": 1761400000 }
```

`model_id` is the model that produced the stored vectors (`null` if none);
`active_model_id` is what new queries use. If they differ, a re-embed is pending.
The payload also carries `phase`, `is_indexing`, `paused`, extraction progress,
`model_real` and `last_reconcile`.

#### `regex_search`

`{ "pattern": "fn \\w+", "page_size": 20 }`. Patterns are capped at 512 bytes,
compiled before execution, and return the same pagination/snippet shape as
`search`.

#### `reindex` (opt-in write)

No arguments. Hidden from `tools/list` and disabled by default. To enable it,
set `"mcp_allow_reindex": true` in config (Settings → Agents) and restart the MCP
client. The daemon re-checks the setting on every call; without a daemon the
tool is unavailable.

### Reading ledger

Five tools persist a reading session per indexed file. State lives in
`<config_dir>/reading_ledger.json` (atomic temp-file + rename), keyed by path.
Every path-bearing tool runs the same scope and denylist checks as
`read_snippet`, and only accepts files present in the index.

- `read_document` — `{ path, offset?, max_tokens?, query? }`. Reads a bounded
  segment at character offsets; `offset` defaults to 0, `max_tokens` is
  64–2048 (default 256, segment capped at `max_tokens × 4` chars). With a
  `query`, the segment centers on the first case-insensitive match at or after
  `offset`. Returns `{ path, offset, next_offset, total_chars, line_start,
  line_end, page, text, truncated, has_more, token_budget }`. Continue by
  passing `offset = next_offset`.
- `save_reading_checkpoint` — `{ path, offset, note? }`. Records the reached
  offset, an optional note and the total character count; existing summaries
  are kept. Returns `{ saved, path, offset, updated_at }`.
- `get_reading_checkpoint` — `{ path }`. Returns `{ found, path, offset,
  total_chars, note, updated_at, summaries }` (or `{ found: false, path }`).
- `list_reading_checkpoints` — no arguments. Returns `{ checkpoints: [...] }`,
  newest first by `updated_at`; each entry carries `summaries_count`.
- `save_reading_summary` — `{ path, start, end, summary }`. Appends a summary
  for the `start..end` range (non-empty, ≤ 64 KiB). Returns
  `{ saved, path, start, end, summaries_count }`.

---

## CLI

```bash
kensaku-cli search "docker error" --json --limit 10
kensaku-cli search "type:pdf invoice" --path ~/Documents
kensaku-cli search 're:"fn \w+"' --ext rs --since 30d
kensaku-cli search "config" --exhaustive --json
kensaku-cli state --json
kensaku-cli mcp
```

Default output is `path<TAB>score<TAB>snippet`; `--json` prints the full
response as pure-ASCII JSON (characters outside ASCII are written as `\uXXXX`,
so the payload survives any Windows console code page). Each result carries
`snippet_truncated`, true when the snippet is a clipped window of a longer text
or delimited row. Exit codes: `0` ok, `1` runtime failure, `2` usage, `3` no
index (launch Kensaku once).

---

## Behavior and limits

- **Read-only by default.** No shell and no network. `reindex` is the only
  write tool and requires the explicit config opt-in plus the daemon.
- Honors the watched folders and exclusions configured in the app.
- Ranked mode fuses fuzzy filename, BM25 content, and static-vector tiers with
  RRF; semantic-only hits below a model-dependent cosine floor are dropped.
- **Chinese queries.** `han_variants_enabled` (default on) expands a Han query
  term with simplified/traditional variants on the query side only (file-name
  fuzzy tier and BM25 tier, OR-ed with the literal term; the index is not
  duplicated). `pinyin_search_enabled` (default on) matches Chinese file names
  by pinyin through a lazy table built from the current entries and keyed by
  index generation: full pinyin as a substring, initials as a prefix, for
  ASCII alphanumeric queries of 2-40 characters. Variant and pinyin hits are
  appended after literal hits, so `match_spans` reflect literal matches only.
- **Evidence fields.** Every ranked result carries `score_breakdown` (its
  components sum to `final_score`, which equals `score`), `match_spans`
  (half-open char offsets of literal matches in `filename`/`path`/`snippet`/
  `content`), and `location` (1-based line/column plus optional PDF/slide page
  and marker) when the content match could be located.
- `exhaustive` skips the ranked tiers and enumerates by path, capped at 10,000.
- No index → tools return a clear error; they never create one.
- Daemon-first sessions avoid opening SQLite, Tantivy or the embedding table in
  the MCP process. Without a daemon, startup cost is once per session; a
  one-shot CLI call pays metadata load, so prefer the MCP session.

---

## Other shipped tools and limits

- **`find_symbol`** — tree-sitter definitions (Rust, Python, JavaScript,
  TypeScript): `{ query, language?, path?, page_size≤50 }` → path, kind, line
  range, one-line signature. Candidates come from the content index; up to
  200 files are parsed per call.
- **`similar_images`** — similar-image lookup by indexed image path:
  `{ path, limit≤50 }`. It is listed only when a real visual encoder exists.
  In shipped builds `active_encoder()` is `None`, so the tool self-hides and
  the visual tier is not part of search.
- **Keyset pagination past the 10k cap** — exhaustive cursors `k2-<hex path>`
  return matches strictly after the last path; `total` is then a windowed
  lower bound (`total_is_lower_bound: true`). Offset cursors (`k1-`) still
  work for ranked pages.
- **`.gitignore` / `.cursorignore` parity** — common pattern syntax, honored
  by default so agents see the same tree developers do; `include_ignored`
  opts out. An excluded parent directory cannot be re-included (git
  semantics).
- **Read-only scoping per root** — `agent_scoped_roots` in config restricts
  search results and `read_snippet`/`find_symbol` paths to those roots;
  out-of-scope requests are rejected, not silently trimmed. Paths are resolved
  before comparison, so `..` and symlink escapes do not pass the check.
- **One-click connect** — Settings → Agents detects Claude Desktop/Code and
  Cursor, merges one config entry atomically (with a `.bak` backup); manual
  JSON stays. Claude Desktop paths follow each platform (`~/Library/
  Application Support` on macOS, `~/.config` on Linux, `%APPDATA%` on
  Windows). CLI: `kensaku-cli connect <client> [--write]`.
- **Loopback HTTP/SSE** — `kensaku-cli serve [--port 8765]`: MCP Streamable
  HTTP on `POST /mcp` (JSON or SSE), read-only `GET /health`, `GET /search?q=`,
  and an SSE keepalive at `GET /events`. Bearer token in
  `<config>/http.token` (0600); loopback bind + per-connection peer check;
  `reindex` is never enabled on this transport. There is no `/ask` route and no
  chat endpoint; Kensaku does not bundle or call an LLM.

## Planned

- **`find_related`** — related-file lookups (same stem, imports, neighbors).
- **Visual agent tools** — text-to-image and similar-image lookups once a real
  visual encoder is wired into search. Read-only and local like everything else.

Technical shape: [ARCHITECTURE.md](ARCHITECTURE.md) §8.
