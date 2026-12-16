//! Simplified/traditional Chinese character variants for query-side expansion.
//!
//! The embedded table is a trimmed subset of the OpenCC character dictionaries
//! (STCharacters.txt / TSCharacters.txt). Only single-character keys with a
//! single single-character value are retained; both simplified -> traditional
//! and traditional -> simplified lookups are resolved at runtime.
//!
//! Source: https://github.com/ByVoid/OpenCC
//! License: Apache-2.0

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Maximum number of variant strings returned by [`expand_term`].
const MAX_EXPANSIONS: usize = 16;

static TABLE: OnceLock<HashMap<char, Vec<char>>> = OnceLock::new();

fn table() -> &'static HashMap<char, Vec<char>> {
    TABLE.get_or_init(parse_table)
}

fn push_variant(map: &mut HashMap<char, Vec<char>>, c: char, v: char) {
    let list = map.entry(c).or_default();
    if !list.contains(&v) {
        list.push(v);
    }
}

fn parse_table() -> HashMap<char, Vec<char>> {
    let mut map: HashMap<char, Vec<char>> = HashMap::new();
    let raw = include_str!("data/han_variants.tsv");
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('\t') else {
            continue;
        };
        let mut ki = key.chars();
        let mut vi = value.chars();
        let (Some(k), Some(v)) = (ki.next(), vi.next()) else {
            continue;
        };
        if ki.next().is_some() || vi.next().is_some() || k == v {
            continue;
        }
        push_variant(&mut map, k, v);
        push_variant(&mut map, v, k);
    }
    for variants in map.values_mut() {
        variants.sort_unstable();
        variants.dedup();
    }
    map
}

/// Returns `true` if the string contains at least one CJK unified ideograph.
pub fn has_han(s: &str) -> bool {
    s.chars().any(is_han)
}

fn is_han(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4DBF}'      // CJK Unified Ideographs Extension A
            | '\u{4E00}'..='\u{9FFF}' // CJK Unified Ideographs
            | '\u{20000}'..='\u{2A6DF}' // Extension B
            | '\u{2A700}'..='\u{2B73F}' // Extension C
            | '\u{2B740}'..='\u{2B81F}' // Extension D
            | '\u{2B820}'..='\u{2CEAF}' // Extension E/F
            | '\u{30000}'..='\u{3134F}' // Extension G
    )
}

/// Returns the known variant characters (simplified <-> traditional) for a
/// single character. Returns an empty vector when the character has no variant
/// or is not a CJK ideograph.
pub fn char_variants(c: char) -> Vec<char> {
    table().get(&c).cloned().unwrap_or_default()
}

/// Expands a query term into its simplified/traditional variant strings.
///
/// The original term is never included in the result. Variants are produced by
/// a per-character bidirectional replacement cartesian product, deduplicated,
/// sorted for a deterministic order, and capped at [`MAX_EXPANSIONS`] entries.
/// Returns an empty vector when the term has no han character or no variant.
pub fn expand_term(term: &str) -> Vec<String> {
    if !has_han(term) {
        return Vec::new();
    }

    let chars: Vec<char> = term.chars().collect();
    let slots: Vec<Vec<char>> = chars
        .iter()
        .map(|&c| {
            let mut alts = Vec::with_capacity(1 + char_variants(c).len());
            alts.push(c);
            for v in char_variants(c) {
                if v != c {
                    alts.push(v);
                }
            }
            alts
        })
        .collect();

    let mut current: Vec<String> = vec![String::new()];
    for alts in &slots {
        let mut next: Vec<String> = Vec::with_capacity(current.len() * alts.len());
        for prefix in &current {
            for &alt in alts {
                let mut candidate = prefix.clone();
                candidate.push(alt);
                next.push(candidate);
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        next.retain(|candidate| seen.insert(candidate.clone()));
        next.sort();
        next.truncate(MAX_EXPANSIONS);
        current = next;
    }

    let original = term.to_string();
    let mut out: Vec<String> = current.into_iter().filter(|s| s != &original).collect();
    out.sort();
    out.dedup();
    out.truncate(MAX_EXPANSIONS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_han_detects_cjk_only() {
        assert!(!has_han(""));
        assert!(!has_han("abc123"));
        assert!(!has_han("!!! ?? --"));
        assert!(has_han("报告"));
        assert!(has_han("a1 你好"));
        assert!(has_han("㐷"));
    }

    #[test]
    fn char_variants_bidirectional() {
        assert!(char_variants('报').contains(&'報'));
        assert!(char_variants('報').contains(&'报'));
        assert!(char_variants('軟').contains(&'软'));
        assert!(char_variants('後').contains(&'后'));
        assert!(char_variants('臺').contains(&'台'));
        assert!(char_variants('a').is_empty());
        assert!(char_variants('件').is_empty());
    }

    #[test]
    fn expand_term_simplified_to_traditional() {
        let variants = expand_term("报告");
        assert!(variants.contains(&"報告".to_string()));
        assert!(!variants.contains(&"报告".to_string()));

        let variants = expand_term("软件");
        assert!(variants.contains(&"軟件".to_string()));
    }

    #[test]
    fn expand_term_traditional_to_simplified() {
        let variants = expand_term("報告");
        assert!(variants.contains(&"报告".to_string()));

        let variants = expand_term("後臺");
        assert!(variants.contains(&"后台".to_string()));
        assert!(variants.contains(&"后臺".to_string()));
    }

    #[test]
    fn expand_term_ascii_and_invariant_return_empty() {
        assert!(expand_term("abc123").is_empty());
        assert!(expand_term("!!!").is_empty());
        // 件 has no variant in the retained one-to-one table.
        assert!(expand_term("件").is_empty());
    }

    #[test]
    fn expand_term_capped_at_sixteen() {
        // Five variant-bearing characters: each has one traditional variant,
        // so the raw cartesian product is 2^5 = 32 before the cap.
        let variants = expand_term("国东车马门");
        assert!(variants.len() <= MAX_EXPANSIONS);
        assert!(!variants.is_empty());
    }

    #[test]
    fn expand_term_is_deterministic_across_calls() {
        let first = expand_term("後臺报告");
        let second = expand_term("後臺报告");
        assert_eq!(first, second);
        let third = expand_term("国东车马门");
        let fourth = expand_term("国东车马门");
        assert_eq!(third, fourth);
    }
}
