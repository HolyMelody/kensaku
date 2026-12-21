//! `kensaku-cli`: script-friendly access to the local Kensaku index.
//!
//! The binary in `src/bin/cli.rs` is a thin wrapper around [`run`]. All output
//! for the machine-readable modes goes to stdout; diagnostics go to stderr.

use crate::agent::{HeadlessIndex, NO_INDEX_MESSAGE, compose_query, connect, http, mcp};

pub const EXIT_OK: i32 = 0;
/// Runtime failure (unreadable config, I/O error, ...).
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_NO_INDEX: i32 = 3;

const DEFAULT_LIMIT: usize = 10;

const USAGE: &str = "\
kensaku-cli — search the local Kensaku index

USAGE:
    kensaku-cli search \"<query>\" [--json] [--limit N] [--exhaustive] [--path P] [--ext E] [--since 7d|30d|1h]
    kensaku-cli state [--json]
    kensaku-cli index [--json] [--timeout SECONDS]
    kensaku-cli mcp
    kensaku-cli serve [--port N]
    kensaku-cli connect <claude-desktop|claude-code|cursor> [--write]
    kensaku-cli --help | -h | help

EXIT CODES:
    0  success
    2  usage error
    3  no Kensaku index found (launch Kensaku once to build it)";

/// Runs the CLI with `args` (including the program name as the first item) and
/// returns the process exit code.
pub fn run<I>(args: I) -> i32
where
    I: IntoIterator<Item = String>,
{
    let mut args = args.into_iter();
    let _program = args.next();
    let args: Vec<String> = args.collect();

    let Some(command) = args.first().map(String::as_str) else {
        println!("{}", USAGE);
        return EXIT_OK;
    };

    match command {
        "search" => run_search(&args[1..]),
        "state" => run_state(&args[1..]),
        "index" => run_index(&args[1..]),
        "mcp" => match mcp::serve() {
            Ok(()) => EXIT_OK,
            Err(e) => {
                eprintln!("kensaku-cli: {}", e);
                EXIT_FAILURE
            }
        },
        "serve" => run_serve(&args[1..]),
        "connect" => connect::run_cli(&args[1..]),
        "-h" | "--help" | "help" => {
            println!("{}", USAGE);
            EXIT_OK
        }
        other => {
            eprintln!("kensaku-cli: unknown command '{}'", other);
            eprintln!();
            eprintln!("{}", USAGE);
            EXIT_USAGE
        }
    }
}

#[derive(Debug)]
struct SearchOptions {
    query: String,
    json: bool,
    limit: usize,
    exhaustive: bool,
    path: Option<String>,
    ext: Option<String>,
    since: Option<String>,
}

impl SearchOptions {
    fn composed_query(&self) -> String {
        compose_query(
            &self.query,
            self.path.as_deref(),
            self.ext.as_deref(),
            self.since.as_deref(),
            self.exhaustive,
        )
    }
}

fn run_search(args: &[String]) -> i32 {
    use crate::agent::PhaseTimer;
    let mut timer = PhaseTimer::start();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", USAGE);
        return EXIT_OK;
    }

    let options = match parse_search_args(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("kensaku-cli: {}", message);
            eprintln!();
            eprintln!("{}", USAGE);
            return EXIT_USAGE;
        }
    };

    if options.query.trim().is_empty() {
        eprintln!("kensaku-cli: search requires a query");
        eprintln!();
        eprintln!("{}", USAGE);
        return EXIT_USAGE;
    }

    timer.mark("parse args");
    let query = options.composed_query();

    // A running daemon owns the hot index: forward the query and skip the
    // local open (config + SQLite load + Tantivy), which is most of a cold run.
    // With no daemon token the probe returns at once and the local read-only
    // path below is unchanged.
    if let Ok(value) = crate::daemon::request(
        "search",
        serde_json::json!({
            "query": query,
            "limit": options.limit,
            "offset": 0,
            "snippets": true,
        }),
    ) && let Ok(response) = serde_json::from_value::<crate::search::SearchResponse>(value)
    {
        timer.mark("daemon search");
        return emit_search_response(&response, options.json, &mut timer);
    }
    timer.mark("daemon probe");

    let index = match open_index() {
        Ok(index) => index,
        Err(code) => return code,
    };
    timer.mark("open index (total)");

    let response = match index.search(&query, options.limit) {
        Ok(response) => response,
        Err(e) => {
            eprintln!("kensaku-cli: search failed: {}", e);
            return EXIT_FAILURE;
        }
    };
    timer.mark("query + snippets");

    emit_search_response(&response, options.json, &mut timer)
}

/// Prints a search response (JSON or tab-separated lines) and returns the exit
/// code. Shared by the daemon-forwarded and the local read-only paths.
fn emit_search_response(
    response: &crate::search::SearchResponse,
    json: bool,
    timer: &mut crate::agent::PhaseTimer,
) -> i32 {
    if json {
        match render_json(response) {
            Ok(encoded) => {
                timer.mark("render json");
                println!("{}", encoded);
                timer.mark("write stdout");
                timer.total("total");
            }
            Err(e) => {
                eprintln!("kensaku-cli: could not encode results: {}", e);
                return EXIT_FAILURE;
            }
        }
        return EXIT_OK;
    }

    for result in &response.results {
        println!(
            "{}\t{:.4}\t{}",
            result.path,
            result.score,
            result.snippet.as_deref().unwrap_or("")
        );
    }

    EXIT_OK
}

fn parse_search_args(args: &[String]) -> Result<SearchOptions, String> {
    let mut query_parts: Vec<String> = Vec::new();
    let mut json = false;
    let mut limit: Option<usize> = None;
    let mut exhaustive = false;
    let mut path = None;
    let mut ext = None;
    let mut since = None;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let (flag, inline_value) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };

        match flag {
            "--json" => {
                json = true;
                i += 1;
            }
            "--exhaustive" => {
                exhaustive = true;
                i += 1;
            }
            "--limit" | "--path" | "--ext" | "--since" => {
                let value = match inline_value {
                    Some(value) => value,
                    None => {
                        i += 1;
                        args.get(i)
                            .cloned()
                            .ok_or_else(|| format!("missing value for {}", flag))?
                    }
                };
                match flag {
                    "--limit" => {
                        let parsed = value
                            .parse::<usize>()
                            .ok()
                            .filter(|limit| *limit > 0)
                            .ok_or_else(|| {
                                format!("--limit expects a positive integer, got '{}'", value)
                            })?;
                        limit = Some(parsed);
                    }
                    "--path" => path = Some(value),
                    "--ext" => ext = Some(value),
                    "--since" => since = Some(value),
                    _ => unreachable!(),
                }
                i += 1;
            }
            _ if arg.starts_with('-') && arg != "-" => {
                return Err(format!("unknown option '{}'", arg));
            }
            _ => {
                query_parts.push(arg.clone());
                i += 1;
            }
        }
    }

    Ok(SearchOptions {
        query: query_parts.join(" "),
        json,
        limit: limit.unwrap_or(DEFAULT_LIMIT),
        exhaustive,
        path,
        ext,
        since,
    })
}

/// One-shot headless crawl: build or refresh the index without a GUI, a
/// daemon or a WebView. This is the entry point for "CLI/MCP only" setups and
/// for scripted verification.
fn run_index(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", USAGE);
        return EXIT_OK;
    }

    let mut json = false;
    let mut timeout_secs = 1800u64;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--timeout" => match iter.next().and_then(|raw| raw.parse::<u64>().ok()) {
                Some(secs) if secs > 0 => timeout_secs = secs,
                _ => {
                    eprintln!("kensaku-cli: '--timeout' needs a positive number of seconds");
                    return EXIT_USAGE;
                }
            },
            other => {
                eprintln!("kensaku-cli: unknown option '{}'", other);
                eprintln!();
                eprintln!("{}", USAGE);
                return EXIT_USAGE;
            }
        }
    }

    let config = crate::config::KensakuConfig::load();
    if !config.is_setup_complete {
        eprintln!(
            "kensaku-cli: setup has not been completed; set \"is_setup_complete\": true and \
             \"watched_dirs\" in {}",
            crate::config::KensakuConfig::config_path().display()
        );
        return EXIT_FAILURE;
    }

    crate::util::memory::configure_allocator();
    let manager = crate::indexer::IndexerManager::new(config);
    manager.start_indexing();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut last = serde_json::Value::Null;
    let mut stable = 0u32;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let state = match manager.state_json() {
            Ok(state) => state,
            Err(e) => {
                eprintln!("kensaku-cli: could not read index state: {}", e);
                return EXIT_FAILURE;
            }
        };
        let indexed = state["content_indexed"].as_u64().unwrap_or(0);
        let previous = last["content_indexed"].as_u64().unwrap_or(u64::MAX);
        let busy = state["is_indexing"].as_bool().unwrap_or(false);
        let extracting = state["extract_done"].as_u64().unwrap_or(0)
            < state["extract_total"].as_u64().unwrap_or(0);

        // Done once the crawl is idle and the content counter has held still
        // across two samples: `is_indexing` briefly flips between phases.
        stable = if !busy && !extracting && indexed == previous {
            stable + 1
        } else {
            0
        };
        last = state;
        if stable >= 2 {
            break;
        }
        if std::time::Instant::now() >= deadline {
            eprintln!(
                "kensaku-cli: indexing did not finish within {}s; continuing in the background is \
                 not supported, rerun with a larger --timeout",
                timeout_secs
            );
            return EXIT_FAILURE;
        }
    }

    if json {
        match render_json(&last) {
            Ok(encoded) => println!("{}", encoded),
            Err(e) => {
                eprintln!("kensaku-cli: could not encode state: {}", e);
                return EXIT_FAILURE;
            }
        }
    } else {
        println!("files: {}", last["files"]);
        println!("content_docs: {}", last["content_docs"]);
        println!("index_bytes: {}", last["index_bytes"]);
        println!("health: {}", last["health"]);
        println!("advice: {}", last["health_advice"].as_str().unwrap_or(""));
    }
    EXIT_OK
}

fn run_state(args: &[String]) -> i32 {
    use crate::agent::PhaseTimer;
    let mut timer = PhaseTimer::start();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", USAGE);
        return EXIT_OK;
    }

    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => {
                eprintln!("kensaku-cli: unknown option '{}'", other);
                eprintln!();
                eprintln!("{}", USAGE);
                return EXIT_USAGE;
            }
        }
    }

    timer.mark("parse args");

    // Same daemon-first shortcut as `search`: a live daemon has the state hot.
    if let Ok(state) = crate::daemon::request("index_state", serde_json::json!({})) {
        timer.mark("daemon state");
        timer.total("total");
        return emit_state(&state, json);
    }
    timer.mark("daemon probe");

    let index = match open_index() {
        Ok(index) => index,
        Err(code) => return code,
    };
    timer.mark("open index (total)");

    let state = match index.state() {
        Ok(state) => state,
        Err(e) => {
            eprintln!("kensaku-cli: could not read index state: {}", e);
            return EXIT_FAILURE;
        }
    };
    timer.mark("state snapshot");
    timer.total("total");

    emit_state(&state, json)
}

/// Prints an index state snapshot (JSON or key/value lines).
fn emit_state(state: &serde_json::Value, json: bool) -> i32 {
    if json {
        match render_json(state) {
            Ok(encoded) => println!("{}", encoded),
            Err(e) => {
                eprintln!("kensaku-cli: could not encode state: {}", e);
                return EXIT_FAILURE;
            }
        }
        return EXIT_OK;
    }

    for key in [
        "files",
        "dirs",
        "content_docs",
        "semantic_units",
        "index_bytes",
    ] {
        println!("{}: {}", key, state[key]);
    }

    match state["model_id"].as_u64() {
        Some(id) => println!("units model: {}", id),
        None => println!("units model: none"),
    }
    println!(
        "active model: {} ({})",
        state["active_model_id"],
        state["model_name"].as_str().unwrap_or("unknown")
    );

    let roots = state["roots"]
        .as_array()
        .map(|roots| {
            roots
                .iter()
                .map(|root| root.as_str().unwrap_or(""))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    println!(
        "roots: {}",
        if roots.is_empty() { "(none)" } else { &roots }
    );
    match state["last_reconcile"].as_u64() {
        Some(secs) => println!("last_reconcile: {}", secs),
        None => println!("last_reconcile: never"),
    }

    EXIT_OK
}

/// `kensaku-cli serve`: loopback HTTP/SSE transport for MCP-style clients.
fn run_serve(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", USAGE);
        return EXIT_OK;
    }

    let port = match http::parse_port(args) {
        Ok(port) => port,
        Err(message) => {
            eprintln!("kensaku-cli: {}", message);
            return EXIT_USAGE;
        }
    };

    let shutdown = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    http::install_ctrl_c();

    match http::serve(&crate::config::KensakuConfig::config_dir(), port, shutdown) {
        Ok(()) => EXIT_OK,
        Err(e) => {
            eprintln!("kensaku-cli: {}", e);
            EXIT_FAILURE
        }
    }
}

/// Serialises `value` as pretty JSON that is pure ASCII: every non-ASCII
/// character is written as a `\uXXXX` escape (a surrogate pair above U+FFFF).
///
/// Machine output has to survive a Windows pipe whose reader still decodes
/// native stdout with the console code page. UTF-8 bytes read as cp936 (GBK)
/// collapse a snippet like `"亚马逊 \"hi\""` into mojibake and eat the `\` in
/// `\"` (0x5C is a valid GBK trail byte), leaving an unescaped quote that
/// breaks the JSON from that record on. ASCII is the same in every one of
/// those code pages, so escaping keeps `--json` parseable everywhere.
fn render_json<T: serde::Serialize>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(value).map(|json| escape_non_ascii(&json))
}

/// Replaces every non-ASCII scalar in `json` with its `\uXXXX` escape.
///
/// Only called on `serde_json` output, where anything outside a string literal
/// is ASCII already; inside a string, a `\uXXXX` escape is as valid as the
/// character itself.
fn escape_non_ascii(json: &str) -> String {
    if json.is_ascii() {
        return json.to_string();
    }
    let mut out = String::with_capacity(json.len() + 16);
    let mut buf = [0u16; 2];
    for ch in json.chars() {
        if ch.is_ascii() {
            out.push(ch);
            continue;
        }
        for unit in ch.encode_utf16(&mut buf) {
            out.push_str(&format!("\\u{:04x}", unit));
        }
    }
    out
}

fn open_index() -> Result<HeadlessIndex, i32> {
    match HeadlessIndex::open() {
        Ok(index) => Ok(index),
        Err(e) => {
            eprintln!("kensaku-cli: {}", e);
            if e == NO_INDEX_MESSAGE {
                Err(EXIT_NO_INDEX)
            } else {
                Err(EXIT_FAILURE)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn composes_path_with_spaces_ext_since_and_exhaustive() {
        let options = parse_search_args(&args(&[
            "hello world",
            "--path",
            "/tmp/My Documents",
            "--ext",
            ".rs",
            "--since",
            "7d",
            "--exhaustive",
        ]))
        .expect("parse");

        assert_eq!(
            options.composed_query(),
            "hello world in:\"/tmp/My Documents\" ext:rs modified:7d mode:exhaustive"
        );
    }

    #[test]
    fn escapes_quotes_and_backslashes_in_path() {
        let options =
            parse_search_args(&args(&["needle", "--path", "/tmp/a\"b\\c"])).expect("parse");

        assert_eq!(options.composed_query(), "needle in:\"/tmp/a\\\"b\\\\c\"");
    }

    #[test]
    fn supports_equals_style_flags_and_plain_query() {
        let options =
            parse_search_args(&args(&["alpha beta", "--limit=25", "--ext=md"])).expect("parse");

        assert_eq!(options.limit, 25);
        assert_eq!(options.composed_query(), "alpha beta ext:md");
    }

    #[test]
    fn rejects_unknown_flags_and_bad_limits() {
        assert!(parse_search_args(&args(&["x", "--nope"])).is_err());
        assert!(parse_search_args(&args(&["x", "--limit", "0"])).is_err());
        assert!(parse_search_args(&args(&["x", "--limit", "many"])).is_err());
        assert!(parse_search_args(&args(&["x", "--limit"])).is_err());
    }

    #[test]
    fn help_and_usage_commands_do_not_touch_the_index() {
        assert_eq!(run(args(&["kensaku-cli", "--help"])), EXIT_OK);
        assert_eq!(run(args(&["kensaku-cli", "help"])), EXIT_OK);
        assert_eq!(run(args(&["kensaku-cli", "not-a-command"])), EXIT_USAGE);
    }

    #[test]
    fn json_output_stays_ascii_and_round_trips_chinese_quotes_newlines_and_long_text() {
        let tricky =
            "第一行 *mz* \"双引号\" 反斜杠\\路径\t制表 结束\r\n第二行 😀 ✓ «»".to_string();
        let long = format!("{}*mz*{}", "长".repeat(200), "尾".repeat(200));
        let response: crate::search::SearchResponse = serde_json::from_value(serde_json::json!({
            "results": [
                {
                    "path": "D:\\资料\\mz-中文引号换行.txt",
                    "filename": "mz-中文引号换行.txt",
                    "snippet": tricky,
                    "snippet_truncated": true,
                    "score": 0.91,
                    "file_size": 1024,
                    "modified": 1_700_000_000u64,
                    "is_dir": false,
                    "match_type": "Both"
                },
                {
                    "path": "D:\\资料\\mz-超长单行.txt",
                    "filename": "mz-超长单行.txt",
                    "snippet": long,
                    "snippet_truncated": false,
                    "score": 0.5,
                    "file_size": 70_000,
                    "modified": 1_700_000_001u64,
                    "is_dir": false,
                    "match_type": "Content"
                }
            ],
            "seq": 7,
            "active_filters": [],
            "hints": [],
            "search_time_ms": 4,
            "total": 2,
            "mode": "ranked"
        }))
        .expect("fixture response deserializes");

        let encoded = render_json(&response).expect("encode");
        assert!(encoded.is_ascii(), "--json bytes must be readable in any code page");
        assert!(encoded.contains("\\u4e2d\\u6587"), "CJK is written as \\uXXXX");
        assert!(
            encoded.contains("\\ud83d\\ude00"),
            "astral chars become UTF-16 surrogate escapes"
        );
        assert!(
            !encoded.contains("第一行") && !encoded.contains("😀"),
            "no raw non-ASCII bytes leak into the payload"
        );

        let decoded: crate::search::SearchResponse =
            serde_json::from_str(&encoded).expect("escaped payload parses back");
        assert_eq!(decoded.results.len(), 2);
        assert_eq!(decoded.results[0].snippet, response.results[0].snippet);
        assert_eq!(decoded.results[0].path, response.results[0].path);
        assert!(decoded.results[0].snippet_truncated);
        assert_eq!(decoded.results[1].snippet, response.results[1].snippet);
        assert!(!decoded.results[1].snippet_truncated);

        // A record persisted before `snippet_truncated` existed still loads.
        let legacy: crate::search::SearchResult = serde_json::from_str(
            r#"{"path":"C:\\a.txt","filename":"a.txt","snippet":null,"score":1.0,
                "file_size":1,"modified":1,"is_dir":false,"match_type":"FileName",
                "best_range":null}"#,
        )
        .expect("legacy result deserializes");
        assert!(!legacy.snippet_truncated);
    }

    #[test]
    fn ascii_json_is_left_byte_identical() {
        let value = serde_json::json!({
            "path": "C:\\plain\\a.txt",
            "snippet": "line1\n\"quoted\" \\ done",
            "truncated": false
        });
        let plain = serde_json::to_string_pretty(&value).expect("encode");
        assert_eq!(render_json(&value).expect("render"), plain);
    }
}
