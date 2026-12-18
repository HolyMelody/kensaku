//! Lazy-load side table for Chinese filename pinyin matching.
//!
//! The pinyin tables are built on demand from the current entry list and kept
//! in a process-level cache keyed by index generation. They are an *additional*
//! lookup layer: `FileEntry` is not extended and nothing pinyin-related stays
//! resident on every entry.
//!
//! Matching model:
//! - `full`: substring (`contains`) match against the concatenated plain
//!   pinyin / ASCII-name key.
//! - `initials`: prefix match against the first-letter key (Hanzi first
//!   letter + ASCII alphanumeric character kept verbatim).
//!
//! Polyphonic characters use the default reading reported by the `pinyin`
//! crate (its first listed pronunciation); heteronym variants are not expanded.

use crate::indexer::walker::FileEntry;
use pinyin::ToPinyin;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Entry indices stored in the side tables.
type EntryId = u32;

/// Generation-keyed lazy pinyin tables built from one materialized entry list.
struct PinyinIndex {
    /// Index generation this table was built for.
    generation: u64,
    /// Pointer and length of the entry slice the table was built from. In one
    /// process the metadata store keeps the same snapshot for a given
    /// generation, so these are stable; they also keep independent stores
    /// that happen to share a generation number (tests) from reusing each
    /// other's table.
    source_ptr: usize,
    source_len: usize,
    /// Full pinyin / ASCII key -> sorted, deduplicated entry indices.
    full: HashMap<String, Vec<EntryId>>,
    /// Initials key -> sorted, deduplicated entry indices.
    initials: HashMap<String, Vec<EntryId>>,
}

static CACHE: OnceLock<Mutex<Option<PinyinIndex>>> = OnceLock::new();

/// Returns true when `q` looks like an ASCII pinyin/alnum query: trimmed,
/// 2..=40 characters, every character an ASCII letter or digit, and at least
/// one letter.
pub fn is_pinyin_query(q: &str) -> bool {
    let trimmed = q.trim();
    if trimmed.len() < 2 || trimmed.len() > 40 {
        return false;
    }
    let mut has_letter = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphabetic() {
            has_letter = true;
        } else if !ch.is_ascii_digit() {
            return false;
        }
    }
    has_letter
}

impl PinyinIndex {
    /// Builds both tables from `entries` using each entry's display name.
    fn build(entries: &[FileEntry], generation: u64) -> Self {
        let mut full: HashMap<String, Vec<EntryId>> = HashMap::new();
        let mut initials: HashMap<String, Vec<EntryId>> = HashMap::new();

        for (idx, entry) in entries.iter().enumerate() {
            let mut full_key = String::new();
            let mut initial_key = String::new();

            for ch in entry.name.chars() {
                if let Some(pinyin) = ch.to_pinyin() {
                    full_key.push_str(pinyin.plain());
                    initial_key.push_str(pinyin.first_letter());
                } else if ch.is_ascii_alphanumeric() {
                    // ASCII letters/digits are kept verbatim, lowercased.
                    let lower = ch.to_ascii_lowercase();
                    full_key.push(lower);
                    initial_key.push(lower);
                }
                // Punctuation, spaces, symbols and unsupported non-ASCII
                // characters are skipped entirely.
            }

            if full_key.is_empty() {
                continue;
            }
            push_index(&mut full, full_key, idx as EntryId);
            push_index(&mut initials, initial_key, idx as EntryId);
        }

        for ids in full.values_mut().chain(initials.values_mut()) {
            ids.sort_unstable();
            ids.dedup();
        }

        Self {
            generation,
            source_ptr: entries.as_ptr() as usize,
            source_len: entries.len(),
            full,
            initials,
        }
    }
}

fn push_index(map: &mut HashMap<String, Vec<EntryId>>, key: String, idx: EntryId) {
    match map.entry(key) {
        Entry::Occupied(mut entry) => entry.get_mut().push(idx),
        Entry::Vacant(entry) => {
            entry.insert(vec![idx]);
        }
    }
}

/// Searches the lazy pinyin side table.
///
/// The table is built on first use and rebuilt whenever `generation` differs
/// from the cached generation (or the entry slice itself is a different one).
/// Non-pinyin queries return an empty result without touching the cache.
///
/// Hits are ranked by how tightly the query matches, not by directory order:
/// an initials key equal to the query first, then initials-prefix hits, then
/// full-pinyin hits. Within a class a shorter key is a closer match, so `mz`
/// puts `民主.md` (`mzmd`) ahead of a 30-character title that also starts
/// with `mz`. The result is truncated to `limit`.
pub fn search_pinyin(
    query: &str,
    entries: &[FileEntry],
    generation: u64,
    limit: usize,
) -> Vec<usize> {
    if !is_pinyin_query(query) {
        return Vec::new();
    }
    let q = query.trim().to_ascii_lowercase();

    let mut cache = CACHE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let stale = match cache.as_ref() {
        Some(index) => {
            index.generation != generation
                || index.source_ptr != entries.as_ptr() as usize
                || index.source_len != entries.len()
        }
        None => true,
    };
    if stale {
        *cache = Some(PinyinIndex::build(entries, generation));
    }

    let index = cache.as_ref().expect("index freshly built");
    // (match class, key length in chars, entry id). Class order:
    // 0 initials == query, 1 initials prefix, 2 full pinyin contains.
    let mut ranked: Vec<(u8, usize, EntryId)> = Vec::new();

    for (key, ids) in &index.initials {
        let class = if key == &q {
            0
        } else if key.starts_with(&q) {
            1
        } else {
            continue;
        };
        let key_len = key.chars().count();
        for &id in ids {
            ranked.push((class, key_len, id));
        }
    }
    for (key, ids) in &index.full {
        if !key.contains(&q) {
            continue;
        }
        let key_len = key.chars().count();
        for &id in ids {
            ranked.push((2, key_len, id));
        }
    }

    // Keep the best class per entry, then order by (class, key length, id).
    ranked.sort_unstable_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
    ranked.dedup_by_key(|x| x.2);
    ranked.sort_unstable();
    ranked.truncate(limit);
    ranked.into_iter().map(|(_, _, id)| id as usize).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn entry(name: &str) -> FileEntry {
        let path = PathBuf::from(name);
        let extension = crate::indexer::walker::intern_extension(
            path.extension().and_then(|e| e.to_str()),
        );
        FileEntry {
            id: 0,
            char_bloom: 0,
            path,
            name: name.to_string(),
            extension,
            size: 0,
            modified: 0,
            is_dir: false,
            dev: 0,
            ino: 0,
            content_pending: false,
        }
    }

    /// Fixture: [0] 年度报告2026.pdf, [1] 报告模板.docx, [2] README.md.
    fn fixture() -> Vec<FileEntry> {
        vec![
            entry("年度报告2026.pdf"),
            entry("报告模板.docx"),
            entry("README.md"),
        ]
    }

    #[test]
    fn is_pinyin_query_accepts_ascii_alnum_with_letter() {
        assert!(is_pinyin_query("niandubaogao"));
        assert!(is_pinyin_query("ndbg"));
        assert!(is_pinyin_query("readme"));
        assert!(is_pinyin_query("a1"));
        assert!(is_pinyin_query("  ndbg  "));
    }

    #[test]
    fn is_pinyin_query_rejects_non_pinyin_inputs() {
        assert!(!is_pinyin_query(""));
        assert!(!is_pinyin_query(" "));
        assert!(!is_pinyin_query("a"));
        assert!(!is_pinyin_query("123"));
        assert!(!is_pinyin_query("!!!"));
        assert!(!is_pinyin_query("你好"));
        assert!(!is_pinyin_query("ni hao"));
        assert!(!is_pinyin_query("你好ni"));
        assert!(!is_pinyin_query(&"x".repeat(41)));
    }

    #[test]
    fn full_pinyin_substring_and_initials_prefix_match() {
        let entries = fixture();
        let generation = 100;

        // Full pinyin substring: 年度报告 -> niandubaogao2026pdf.
        assert_eq!(search_pinyin("niandubaogao", &entries, generation, 200), vec![0]);
        // Full pinyin substring shared by both Chinese-named entries; ties
        // break on the shorter key, so 报告模板 (baogaomobandocx) comes first.
        assert_eq!(search_pinyin("baogao", &entries, generation, 200), vec![1, 0]);
        // Initials prefix: 年度报告 -> ndbg2026pdf.
        assert_eq!(search_pinyin("ndbg", &entries, generation, 200), vec![0]);
        // ASCII name matched through the ASCII key path.
        assert_eq!(search_pinyin("readme", &entries, generation, 200), vec![2]);
    }

    #[test]
    fn non_pinyin_queries_return_empty() {
        let entries = fixture();
        let generation = 101;
        assert!(search_pinyin("!!!", &entries, generation, 200).is_empty());
        assert!(search_pinyin("你好", &entries, generation, 200).is_empty());
        assert!(search_pinyin("a", &entries, generation, 200).is_empty());
        assert!(search_pinyin("123", &entries, generation, 200).is_empty());
    }

    #[test]
    fn limit_truncates_sorted_hits() {
        let mut entries = fixture();
        entries.push(entry("报告汇总.xlsx")); // full key baogaohuizongxlsx
        let generation = 102;

        // Shorter keys are tighter matches: 报告模板 (baogaomobandocx, 15),
        // 报告汇总 (baogaohuizongxlsx, 17), 年度报告 (niandubaogao2026pdf, 20).
        let unlimited = search_pinyin("baogao", &entries, generation, 200);
        assert_eq!(unlimited, vec![1, 3, 0]);

        let limited = search_pinyin("baogao", &entries, generation, 1);
        assert_eq!(limited, vec![1]);
    }

    #[test]
    fn shorter_initials_key_ranks_first() {
        // The "mz" query: 民主.md (initials "mzmd") must beat a long title that
        // also starts with mz (毛泽东思想万岁 -> "mzdsxwwspdf").
        let entries = vec![
            entry("毛泽东思想万岁.pdf"),
            entry("民主.md"),
            entry("民族.md"),
        ];
        let hits = search_pinyin("mz", &entries, 300, 200);
        assert_eq!(hits, vec![1, 2, 0]);
    }

    #[test]
    fn table_is_rebuilt_when_generation_changes() {
        let first = fixture();
        let gen_a = 200;
        // Shorter key first: 报告模板 (baogaomobandocx) before 年度报告 (niandubaogao2026pdf).
        assert_eq!(search_pinyin("baogao", &first, gen_a, 200), vec![1, 0]);

        // New generation with a completely different entry list: the stale
        // table must be discarded and rebuilt from the new entries.
        let second = vec![entry("README.md")];
        let gen_b = 201;
        assert!(search_pinyin("baogao", &second, gen_b, 200).is_empty());
        assert_eq!(search_pinyin("readme", &second, gen_b, 200), vec![0]);
    }
}
