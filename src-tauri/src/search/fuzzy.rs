use crate::indexer::walker::FileEntry;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use rayon::prelude::*;
use std::sync::{Mutex, OnceLock};

/// Process-wide dedicated rayon pool for name fuzzy search. Kept separate from
/// the global pool so a large name scan cannot starve indexing / extraction
/// workers, and its size is capped by `name_search_threads`.
static NAME_POOL: OnceLock<Mutex<Option<rayon::ThreadPool>>> = OnceLock::new();

fn name_pool() -> &'static Mutex<Option<rayon::ThreadPool>> {
    NAME_POOL.get_or_init(|| Mutex::new(None))
}

/// Sets the dedicated name-search pool size. The value is clamped to 1..=8;
/// `0` is treated as the default. If the pool cannot be built, the search
/// falls back to the global rayon pool.
pub fn set_name_search_threads(n: usize) {
    let n = n.clamp(1, 8);
    match rayon::ThreadPoolBuilder::new()
        .num_threads(n)
        .build()
    {
        Ok(pool) => {
            let mut guard = name_pool()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *guard = Some(pool);
        }
        Err(_) => {
            // Pool construction failed; leave the global pool fallback in place.
        }
    }
}

/// Runs `f` on the dedicated name-search pool when one is configured;
/// otherwise runs it on the global rayon pool.
fn with_name_pool<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    let guard = name_pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_ref() {
        Some(pool) => pool.install(f),
        None => f(),
    }
}

/// Computes a 64-bit character presence bitmask for fast prefiltering.
pub fn compute_char_mask(text: &str) -> u64 {
    let mut mask = 0u64;
    for ch in text.chars() {
        let ch_lower = ch.to_ascii_lowercase();
        let bit = match ch_lower {
            'a'..='z' => ch_lower as u8 - b'a',
            '0'..='9' => 26 + (ch_lower as u8 - b'0'),
            '_' => 36,
            '-' => 37,
            '.' => 38,
            '/' | '\\' => 39,
            ' ' => 40,
            _ => 41 + ((ch as u32 % 23) as u8),
        };
        mask |= 1u64 << (bit & 63);
    }
    mask
}

/// Scores one entry for a parsed pattern. Callers provide the matcher and
/// scratch buffers so parallel workers can keep their own state.
fn score_entry(
    pattern: &Pattern,
    matcher: &mut Matcher,
    char_buf: &mut Vec<char>,
    indices: &mut Vec<u32>,
    entry: &FileEntry,
    query_mask: u64,
    match_path: bool,
) -> Option<u32> {
    // Char-bloom prefilter: 64-bit letter mask per name.
    if !match_path && (entry.char_bloom & query_mask) != query_mask {
        return None;
    }
    let path_str = entry.path.to_string_lossy();
    let path_score = tight_match(pattern, Utf32Str::new(&path_str, char_buf), matcher, indices)?;
    let mut final_score = path_score;
    if let Some(name_score) = tight_match(
        pattern,
        Utf32Str::new(&entry.name, char_buf),
        matcher,
        indices,
    ) {
        final_score += name_score * 2;
    }
    Some(final_score)
}

/// How many characters a fuzzy match may skip inside one pattern atom before
/// it stops being a near-typo hit.
///
/// A fuzzy match is a subsequence match: `m…z` matches `p83-menu-zoom.png`
/// as surely as it matches `mz.txt`. On a large corpus that turned every
/// short query into a list of unrelated names (a two-letter `mz` matched
/// hundreds of files through scattered letters). A typo drops or repeats
/// one or two characters, so the matched characters of one atom must sit
/// within `len + slack` character positions of each other. Short atoms get
/// slack 1 so `m_z` still matches `mz`; longer atoms allow a quarter of
/// their length (at least one).
fn allowed_slack(needle_chars: usize) -> usize {
    (needle_chars / 4).max(1)
}

/// True when the matched character indices of one atom are contiguous enough
/// to be a near-typo of the needle rather than letters scattered over the
/// haystack.
fn indices_are_tight(indices: &[u32], needle_chars: usize) -> bool {
    if indices.is_empty() || needle_chars == 0 {
        return false;
    }
    let (mut min, mut max) = (u32::MAX, 0u32);
    for &index in indices {
        min = min.min(index);
        max = max.max(index);
    }
    let span = (max - min + 1) as usize;
    span <= needle_chars + allowed_slack(needle_chars)
}

/// Scores `pattern` against `haystack` and returns `None` unless every
/// non-negative atom matched tightly (see [`indices_are_tight`]).
fn tight_match(
    pattern: &Pattern,
    haystack: Utf32Str<'_>,
    matcher: &mut Matcher,
    indices: &mut Vec<u32>,
) -> Option<u32> {
    let mut total = 0u32;
    for atom in &pattern.atoms {
        indices.clear();
        let score = atom.indices(haystack, matcher, indices)?;
        if !atom.negative && !indices_are_tight(indices, atom.needle_text().len()) {
            return None;
        }
        total += u32::from(score);
    }
    Some(total)
}

pub struct FuzzySearcher {
    matcher: Matcher,
}

impl Default for FuzzySearcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FuzzySearcher {
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
        }
    }

    pub fn search(
        &mut self,
        query: &str,
        all_entries: &[FileEntry],
        candidate_indices: &[usize],
        limit: usize,
    ) -> Vec<(usize, u32)> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
        let query_mask = compute_char_mask(trimmed);
        let match_path = trimmed.contains('/') || trimmed.contains('\\');

        // Large candidate sets (1M-file corpora) are scored across the rayon
        // pool; small ones stay sequential so a keystroke never pays
        // scheduling overhead.
        const PARALLEL_THRESHOLD: usize = 20_000;
        let mut scored_indices: Vec<(usize, u32)> = if candidate_indices.len() >= PARALLEL_THRESHOLD
        {
            with_name_pool(|| {
                candidate_indices
                    .par_iter()
                    .map_init(
                        || {
                            (
                                Matcher::new(Config::DEFAULT.match_paths()),
                                Vec::new(),
                                Vec::new(),
                            )
                        },
                        |(matcher, char_buf, indices), &orig_idx| {
                            all_entries.get(orig_idx).and_then(|entry| {
                                score_entry(
                                    &pattern,
                                    matcher,
                                    char_buf,
                                    indices,
                                    entry,
                                    query_mask,
                                    match_path,
                                )
                                .map(|score| (orig_idx, score))
                            })
                        },
                    )
                    .flatten()
                    .collect()
            })
        } else {
            let mut char_buf = Vec::new();
            let mut indices = Vec::new();
            let mut scored = Vec::new();
            for &orig_idx in candidate_indices {
                let Some(entry) = all_entries.get(orig_idx) else {
                    continue;
                };
                if let Some(score) = score_entry(
                    &pattern,
                    &mut self.matcher,
                    &mut char_buf,
                    &mut indices,
                    entry,
                    query_mask,
                    match_path,
                ) {
                    scored.push((orig_idx, score));
                }
            }
            scored
        };

        // Top-k heap/selection using select_nth_unstable: O(N) instead of O(N log N)
        if scored_indices.len() > limit {
            scored_indices.select_nth_unstable_by(limit, |a, b| b.1.cmp(&a.1));
            scored_indices.truncate(limit);
        }
        scored_indices.sort_by_key(|a| std::cmp::Reverse(a.1));

        scored_indices
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// (query, expected file) pairs used by the ranking tests. The expected
    /// value is matched against the entry path suffix.
    const CASES: &[(&str, &str)] = &[
        ("cargo", "Cargo.toml"),
        ("app", "App.tsx"),
        ("search", "search/mod.rs"),
        ("readme", "README.md"),
        ("fuzzy", "fuzzy.rs"),
        ("settings", "settings.json"),
    ];

    /// Builds an entry from a repo-relative path. The display name mirrors the
    /// relative path, so the name-based char-bloom prefilter sees the same
    /// characters as the path that nucleo scores.
    fn entry(relative: &str) -> FileEntry {
        let path = PathBuf::from(relative);
        let extension =
            crate::indexer::walker::intern_extension(path.extension().and_then(|e| e.to_str()));
        FileEntry {
            id: 0,
            char_bloom: compute_char_mask(relative),
            path,
            name: relative.to_string(),
            extension,
            size: 0,
            modified: 0,
            is_dir: false,
            dev: 0,
            ino: 0,
            content_pending: false,
        }
    }

    fn fixture() -> Vec<FileEntry> {
        [
            "repo/Cargo.toml",
            "repo/app/App.tsx",
            "repo/src/search/mod.rs",
            "repo/README.md",
            "repo/src/main.rs",
            "repo/src/search/fuzzy.rs",
            "repo/config/settings.json",
            "repo/notes.md",
            "repo/package.json",
            "repo/tsconfig.json",
            "repo/vite.config.ts",
            "repo/src/lib.rs",
            "repo/index.html",
            "repo/styles.css",
            "repo/src/embed/model.rs",
        ]
        .into_iter()
        .map(entry)
        .collect()
    }

    fn index_of(entries: &[FileEntry], expected: &str) -> usize {
        entries
            .iter()
            .position(|e| Path::new(expected) == e.path || e.path.ends_with(expected))
            .unwrap_or_else(|| panic!("fixture has no entry matching {expected}"))
    }

    #[test]
    fn expected_files_rank_in_top_three() {
        let entries = fixture();
        let candidates: Vec<usize> = (0..entries.len()).collect();
        let mut searcher = FuzzySearcher::new();

        for &(query, expected) in CASES {
            let results = searcher.search(query, &entries, &candidates, 50);
            assert!(!results.is_empty(), "query {query:?} returned nothing");

            let top_three: Vec<&Path> = results
                .iter()
                .take(3)
                .map(|&(idx, _)| entries[idx].path.as_path())
                .collect();
            assert!(
                top_three.iter().any(|path| path.ends_with(expected)),
                "query {query:?}: expected {expected} in top 3, got {top_three:?}"
            );
        }
    }

    #[test]
    fn gibberish_query_does_not_match_fixture_file_names() {
        // #177 was reported as filename noise, and fuzzy is the tier that runs
        // before the semantic one. A random-letter query must not match names.
        let entries = fixture();
        let candidates: Vec<usize> = (0..entries.len()).collect();
        let mut searcher = FuzzySearcher::new();
        let results = searcher.search("kjhdfkhoqiuw", &entries, &candidates, 50);
        assert!(
            results.is_empty(),
            "gibberish matched file names: {:?}",
            results
                .iter()
                .map(|(i, s)| (&entries[*i].path, *s))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn scattered_subsequence_letters_are_not_a_fuzzy_match() {
        // A two-letter query is a subsequence of a huge share of file names:
        // `mz` "matched" menu-zoom, amzn, Magzine and Zk-SNARKs and pushed
        // the real pinyin-initial hits (民主.md) to the bottom of the list.
        // Only tight (near-typo) matches belong in the fuzzy tier.
        let entries: Vec<FileEntry> = [
            "p83-menu-zoom.png",
            "amzn.json",
            "Magzine",
            "mz_notes.md",
            "mz.py",
        ]
        .into_iter()
        .map(entry)
        .collect();
        let candidates: Vec<usize> = (0..entries.len()).collect();
        let mut searcher = FuzzySearcher::new();
        let results = searcher.search("mz", &entries, &candidates, 50);
        let names: Vec<&str> = results
            .iter()
            .map(|&(idx, _)| entries[idx].name.as_str())
            .collect();
        // Contiguous "mz" still matches (mz_notes.md, mz.py, amzn.json);
        // scattered m…z across a longer name does not.
        assert!(
            names.contains(&"mz_notes.md") && names.contains(&"mz.py"),
            "contiguous matches must stay, got {names:?}"
        );
        assert!(
            !names.contains(&"p83-menu-zoom.png") && !names.contains(&"Magzine"),
            "scattered subsequences must not match, got {names:?}"
        );
    }

    #[test]
    fn near_typo_still_matches_a_dropped_or_repeated_letter() {
        // The tier exists for typos: one dropped letter keeps the matched
        // characters within the allowed span, so these still match.
        let entries: Vec<FileEntry> = ["settings.json", "receive.rs", "Cargo.toml"]
            .into_iter()
            .map(entry)
            .collect();
        let candidates: Vec<usize> = (0..entries.len()).collect();
        let mut searcher = FuzzySearcher::new();
        for (query, expected) in [
            ("setings", "settings.json"),
            ("recive", "receive.rs"),
            ("carg", "Cargo.toml"),
        ] {
            let results = searcher.search(query, &entries, &candidates, 50);
            let names: Vec<&str> = results
                .iter()
                .map(|&(idx, _)| entries[idx].name.as_str())
                .collect();
            assert!(
                names.contains(&expected),
                "query {query:?} should still match {expected}, got {names:?}"
            );
        }
    }

    #[test]
    fn char_bloom_prefilter_keeps_valid_matches() {
        let entries = fixture();
        let candidates: Vec<usize> = (0..entries.len()).collect();
        let mut searcher = FuzzySearcher::new();

        for &(query, expected) in CASES {
            let expected_idx = index_of(&entries, expected);
            let query_mask = compute_char_mask(query);

            // The expected file must pass the char-bloom prefilter ...
            assert_eq!(
                entries[expected_idx].char_bloom & query_mask,
                query_mask,
                "query {query:?}: {expected} fails the char-bloom prefilter"
            );

            // ... and therefore survive into the search results.
            let results = searcher.search(query, &entries, &candidates, 50);
            assert!(
                results.iter().any(|&(idx, _)| idx == expected_idx),
                "query {query:?}: {expected} was dropped before scoring"
            );
        }
    }

    #[test]
    fn dedicated_pool_settings_do_not_change_results() {
        let entries = fixture();
        let candidates: Vec<usize> = (0..entries.len()).collect();

        let mut baseline = FuzzySearcher::new();
        let base = baseline.search("cargo", &entries, &candidates, 50);

        // Exercise the setter across the clamp range, including 0 and oversized
        // values; results must match the baseline regardless of pool size.
        for threads in [0, 1, 2, 4, 8, 12, 64] {
            set_name_search_threads(threads);
            let mut searcher = FuzzySearcher::new();
            let results = searcher.search("cargo", &entries, &candidates, 50);
            assert_eq!(
                results.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
                base.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
                "thread count {threads} changed the name search results"
            );
        }
    }

    #[test]
    fn prefilter_drops_only_files_without_query_chars() {
        let entries = fixture();
        let candidates: Vec<usize> = (0..entries.len()).collect();
        let mut searcher = FuzzySearcher::new();

        // Reference scan without the prefilter: every entry the matcher would
        // accept (including the tightness gate) is expected to survive the
        // char-bloom check and reach scoring.
        let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
        let mut buf = Vec::new();
        let mut indices = Vec::new();

        for &(query, _) in CASES {
            let query_mask = compute_char_mask(query);
            let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);

            let mut expected_matches = Vec::new();
            for (idx, entry) in entries.iter().enumerate() {
                let path = entry.path.to_string_lossy();
                let accepted = tight_match(
                    &pattern,
                    Utf32Str::new(&path, &mut buf),
                    &mut matcher,
                    &mut indices,
                )
                .is_some()
                    || tight_match(
                        &pattern,
                        Utf32Str::new(&entry.name, &mut buf),
                        &mut matcher,
                        &mut indices,
                    )
                    .is_some();
                if accepted && entry.char_bloom & query_mask == query_mask {
                    expected_matches.push(idx);
                }
            }

            let results = searcher.search(query, &entries, &candidates, 50);
            for idx in expected_matches {
                assert!(
                    results.iter().any(|&(result_idx, _)| result_idx == idx),
                    "query {query:?}: entry {} was dropped by the prefilter",
                    entries[idx].name
                );
            }
        }
    }
}
