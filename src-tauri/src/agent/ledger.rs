//! Reading ledger: per-file checkpoints and summaries persisted as a small
//! JSON file next to the Kensaku config.
//!
//! The ledger is the "continue reading" surface for an AI agent: tools read a
//! document in bounded segments, record where the reader stopped, attach free
//! notes, and persist section summaries that later calls can list.
//!
//! All core functions take an explicit `store_path` so tests can isolate each
//! ledger; the public wrapper resolves the default path from the config dir.
//! A process-level [`Mutex`] serializes reads and writes, and the on-disk file
//! is updated atomically (temp file + rename).

use crate::config::KensakuConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const LEDGER_VERSION: u32 = 1;
/// Hard cap on one summary body, so a runaway call cannot bloat the ledger.
const MAX_SUMMARY_BYTES: usize = 64 * 1024;

/// One persisted summary for a range of a document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ReadingSummary {
    pub start: usize,
    pub end: usize,
    pub summary: String,
    pub created_at: u64,
}

/// A checkpoint plus accumulated summaries for one indexed path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct LedgerEntry {
    pub path: String,
    pub offset: usize,
    pub total_chars: usize,
    pub note: String,
    pub updated_at: u64,
    pub summaries: Vec<ReadingSummary>,
}

/// On-disk ledger document.
///
/// `Default` stamps the current version instead of zero: a fresh ledger used to
/// be written with `"version": 0`, which made every new file look older than
/// the format it was written in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LedgerFile {
    pub version: u32,
    pub entries: BTreeMap<String, LedgerEntry>,
}

impl Default for LedgerFile {
    fn default() -> Self {
        Self {
            version: LEDGER_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

/// Process-wide lock guarding ledger read-modify-write cycles.
static LEDGER_LOCK: Mutex<()> = Mutex::new(());

/// Default ledger location: `<config_dir>/reading_ledger.json`.
pub fn default_store_path() -> PathBuf {
    KensakuConfig::config_dir().join("reading_ledger.json")
}

/// Reads the ledger from `store_path`. A missing or unreadable file yields an
/// empty ledger rather than an error: the ledger is advisory state, not input.
fn load(store_path: &Path) -> LedgerFile {
    let Ok(raw) = fs::read_to_string(store_path) else {
        return LedgerFile::default();
    };
    serde_json::from_str::<LedgerFile>(&raw).unwrap_or_else(|_| LedgerFile {
        version: LEDGER_VERSION,
        entries: BTreeMap::new(),
    })
}

/// Atomically writes `ledger` to `store_path`. Writes a sibling temp file first,
/// then renames over the target so a crash leaves either the old or the new
/// file, never a half-written one.
fn save(store_path: &Path, ledger: &LedgerFile) -> Result<(), String> {
    if let Some(parent) = store_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("could not create ledger dir {}: {}", parent.display(), e))?;
    }
    let bytes = serde_json::to_vec(ledger)
        .map_err(|e| format!("could not serialize ledger: {}", e))?;
    let tmp = store_path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, &bytes)
        .map_err(|e| format!("could not write ledger temp file: {}", e))?;
    if let Err(e) = fs::rename(&tmp, store_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("could not persist ledger: {}", e));
    }
    Ok(())
}

/// Saves or updates the checkpoint for `path`. Existing summaries are kept.
/// Returns the entry's `updated_at` timestamp.
pub fn save_checkpoint(
    store_path: &Path,
    path: &str,
    offset: usize,
    total_chars: usize,
    note: &str,
    updated_at: u64,
) -> Result<u64, String> {
    let _guard = LEDGER_LOCK.lock().map_err(|e| format!("ledger lock: {}", e))?;
    let mut ledger = load(store_path);
    let entry = ledger.entries.entry(path.to_string()).or_default();
    entry.path = path.to_string();
    entry.offset = offset;
    entry.total_chars = total_chars;
    entry.note = note.to_string();
    entry.updated_at = updated_at;
    save(store_path, &ledger)?;
    Ok(updated_at)
}

/// Looks up the checkpoint for `path`, if any.
pub fn get_checkpoint(store_path: &Path, path: &str) -> Option<LedgerEntry> {
    let _guard = LEDGER_LOCK.lock().ok()?;
    load(store_path).entries.get(path).cloned()
}

/// Lists all checkpoints, newest first by `updated_at`.
pub fn list_checkpoints(store_path: &Path) -> Vec<LedgerEntry> {
    let Ok(_guard) = LEDGER_LOCK.lock() else {
        return Vec::new();
    };
    let mut entries: Vec<LedgerEntry> = load(store_path).entries.into_values().collect();
    entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    entries
}

/// Appends a summary for the range `start..end` to the entry for `path`.
///
/// Validation: `summary` non-empty, `start < end`, body within 64 KiB.
/// Returns the total summaries count after appending.
pub fn save_summary(
    store_path: &Path,
    path: &str,
    start: usize,
    end: usize,
    summary: &str,
    created_at: u64,
) -> Result<usize, String> {
    let _guard = LEDGER_LOCK.lock().map_err(|e| format!("ledger lock: {}", e))?;
    let summary = summary.trim();
    if summary.is_empty() {
        return Err("Invalid params: 'summary' must be non-empty".to_string());
    }
    if start >= end {
        return Err("Invalid params: 'start' must be less than 'end'".to_string());
    }
    if summary.len() > MAX_SUMMARY_BYTES {
        return Err(format!(
            "Invalid params: 'summary' exceeds the {} byte limit",
            MAX_SUMMARY_BYTES
        ));
    }
    let mut ledger = load(store_path);
    let entry = ledger.entries.entry(path.to_string()).or_default();
    entry.path = path.to_string();
    entry.summaries.push(ReadingSummary {
        start,
        end,
        summary: summary.to_string(),
        created_at,
    });
    let count = entry.summaries.len();
    save(store_path, &ledger)?;
    Ok(count)
}

/// A bounded segment of a document, addressed in character offsets.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    /// Character offset the segment starts at (may back off from the requested
    /// `offset` to center a query hit).
    pub offset: usize,
    /// Next offset to pass back in when continuing: the half-open end of this
    /// segment.
    pub next_offset: usize,
    /// Total character count of the source text.
    pub total_chars: usize,
    /// 1-based line number of the segment's first line.
    pub line_start: usize,
    /// 1-based line number of the segment's last line.
    pub line_end: usize,
    /// The segment text.
    pub text: String,
    /// Whether the segment ends before the source text does.
    pub truncated: bool,
    /// Alias of [`truncated`], kept for callers that read "has more".
    pub has_more: bool,
    /// Page number inferred from the nearest `--- Page N ---` marker before the
    /// segment start, if any.
    pub page: Option<usize>,
}

/// Reads up to `max_chars` characters from `text` starting at `offset`.
///
/// Offsets are character offsets (UTF-8 code points), not byte offsets. With a
/// `query`, the first case-insensitive match at or after `offset` is located
/// and the segment start backs off about a quarter of the window so the hit
/// sits inside the segment. Without a query, reading starts at `offset`.
///
/// `next_offset` is the half-open end: the next call passes
/// `offset = next_offset` to continue without overlap or gap.
pub fn read_segment(
    text: &str,
    offset: usize,
    max_chars: usize,
    query: Option<&str>,
) -> Segment {
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let max_chars = max_chars.max(1);
    let offset = offset.min(total);

    let mut start = offset;
    if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
        if let Some(hit) = find_case_insensitive_hit(&chars, q, offset) {
            let back = max_chars / 4;
            start = hit.saturating_sub(back);
        }
    }

    let take = max_chars.min(total - start);
    let end = start + take;
    let segment_text: String = chars[start..end].iter().collect();

    let line_start = count_newlines_before(&chars, start) + 1;
    let line_end = line_start + segment_text.matches('\n').count();
    let truncated = end < total;

    Segment {
        offset: start,
        next_offset: end,
        total_chars: total,
        line_start,
        line_end,
        text: segment_text,
        truncated,
        has_more: truncated,
        page: page_before(text, start),
    }
}

/// Finds the first case-insensitive match of `query` at or after `from`.
fn find_case_insensitive_hit(chars: &[char], query: &str, from: usize) -> Option<usize> {
    let q: Vec<char> = query.chars().collect();
    if q.is_empty() || q.len() > chars.len() {
        return None;
    }
    for i in from..=chars.len() - q.len() {
        let mut matched = true;
        for (j, qc) in q.iter().enumerate() {
            if chars[i + j].to_ascii_lowercase() != qc.to_ascii_lowercase() {
                matched = false;
                break;
            }
        }
        if matched {
            return Some(i);
        }
    }
    None
}

/// Number of `\n` characters among the first `chars[..at]`.
fn count_newlines_before(chars: &[char], at: usize) -> usize {
    chars[..at.min(chars.len())].iter().filter(|c| **c == '\n').count()
}

/// Page number of the nearest `--- Page N ---` marker on the same line or an
/// earlier line than `at`. The marker line is read in full even when `at`
/// lands mid-line.
fn page_before(text: &str, at: usize) -> Option<usize> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let line_of_at = count_newlines_before(&text.chars().collect::<Vec<_>>(), at);
    let mut page = None;
    for line in &lines[..=line_of_at.min(lines.len() - 1)] {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("--- Page ") else {
            continue;
        };
        let digits: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<usize>() {
            page = Some(n);
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_store(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "kensaku-ledger-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn segment_continuation_covers_full_text_without_gap() {
        let text = "alpha line\nbeta line with needle\nomega line\n".repeat(4);
        let mut offset = 0usize;
        let mut rebuilt = String::new();
        let total = text.chars().count();
        loop {
            let seg = read_segment(&text, offset, 20, None);
            rebuilt.push_str(&seg.text);
            assert_eq!(seg.offset, offset);
            assert_eq!(seg.total_chars, total);
            if !seg.has_more {
                assert!(!seg.truncated);
                break;
            }
            offset = seg.next_offset;
            assert!(offset <= total);
        }
        assert_eq!(rebuilt, text, "continuation must cover every character");
    }

    #[test]
    fn segment_centers_query_hit_and_reports_page() {
        let text = [
            "--- Page 1 ---",
            "first paragraph",
            "--- Page 2 ---",
            "needle here",
        ]
        .join("\n");
        let seg = read_segment(&text, 0, 32, Some("NEEDLE"));
        assert!(seg.text.to_ascii_lowercase().contains("needle"));
        // The hit sits on page 2; start backs off so the marker is before it.
        assert_eq!(seg.page, Some(2));
        assert!(seg.line_start >= 1);
    }

    #[test]
    fn segment_missing_query_starts_at_offset() {
        let text = "aaaa\nbbbb\ncccc\n";
        let seg = read_segment(text, 5, 4, None);
        assert_eq!(seg.offset, 5);
        assert_eq!(seg.text, "bbbb");
        assert!(seg.has_more);
        let seg2 = read_segment(text, seg.next_offset, 16, None);
        assert!(!seg2.has_more);
    }

    #[test]
    fn checkpoint_save_get_list_and_summary_round_trip() {
        let store = temp_store("checkpoint");
        let at = 1_700_000_000u64;

        let saved_at = save_checkpoint(
            &store,
            "/docs/a.txt",
            1234,
            50_000,
            "note one",
            at,
        )
        .unwrap();
        assert_eq!(saved_at, at);

        let entry = get_checkpoint(&store, "/docs/a.txt").unwrap();
        assert_eq!(entry.offset, 1234);
        assert_eq!(entry.total_chars, 50_000);
        assert_eq!(entry.note, "note one");
        assert!(entry.summaries.is_empty());
        assert!(get_checkpoint(&store, "/docs/missing.txt").is_none());

        let count = save_summary(&store, "/docs/a.txt", 0, 4000, "first section", at).unwrap();
        assert_eq!(count, 1);
        let count = save_summary(&store, "/docs/a.txt", 4000, 8000, "second section", at + 1)
            .unwrap();
        assert_eq!(count, 2);

        let entries = list_checkpoints(&store);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].summaries.len(), 2);

        // A fresh load simulates a new process: state must survive the reload.
        let reloaded = load(&store);
        let entry = &reloaded.entries["/docs/a.txt"];
        assert_eq!(entry.offset, 1234);
        assert_eq!(entry.summaries.len(), 2);
        assert_eq!(entry.summaries[0].summary, "first section");
    }

    #[test]
    fn summary_rejects_invalid_ranges_and_empty_body() {
        let store = temp_store("summary-validation");
        assert!(save_summary(&store, "/x.txt", 5, 3, "body", 1).is_err());
        assert!(save_summary(&store, "/x.txt", 0, 10, "   ", 1).is_err());
        let big = "x".repeat(MAX_SUMMARY_BYTES + 1);
        assert!(save_summary(&store, "/x.txt", 0, 10, &big, 1).is_err());
        assert!(save_summary(&store, "/x.txt", 0, 10, "ok", 1).is_ok());
    }

    #[test]
    fn corrupt_or_missing_store_loads_empty() {
        let store = temp_store("corrupt");
        assert!(load(&store).entries.is_empty());
        fs::write(&store, "{not json").unwrap();
        assert!(load(&store).entries.is_empty());
    }
}
