use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{
    catalog::IndexedEntry,
    types::{ItemType, LaunchItem, UsageRecord},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    All,
    App,
    File,
    Command,
    Web,
    Plugin,
    Window,
}

impl SearchScope {
    pub fn matches(self, item_type: ItemType) -> bool {
        match self {
            SearchScope::All => true,
            SearchScope::App => item_type == ItemType::App,
            SearchScope::File => matches!(item_type, ItemType::File | ItemType::Folder),
            SearchScope::Command => item_type == ItemType::Command,
            SearchScope::Web => item_type == ItemType::Web,
            SearchScope::Plugin => item_type == ItemType::Plugin,
            SearchScope::Window => item_type == ItemType::Window,
        }
    }
}

pub fn parse_scope(raw: &str) -> (SearchScope, &str) {
    let trimmed = raw.trim();
    const PREFIXES: &[(&str, SearchScope)] = &[
        ("app:", SearchScope::App),
        ("cmd:", SearchScope::Command),
        ("web:", SearchScope::Web),
        ("plugin:", SearchScope::Plugin),
        ("file:", SearchScope::File),
        ("win:", SearchScope::Window),
    ];
    let lower = trimmed.to_ascii_lowercase();
    for &(prefix, scope) in PREFIXES {
        if lower.starts_with(prefix) {
            return (scope, trimmed[prefix.len()..].trim());
        }
    }
    (SearchScope::All, trimmed)
}

fn fuzzy_subsequence_score(query: &str, candidate: &str) -> Option<i64> {
    if query.is_empty() || candidate.is_empty() {
        return None;
    }
    let q_chars: Vec<char> = query.chars().collect();
    let mut qi = 0usize;
    let mut consecutive = 0i64;
    let mut bonus = 0i64;
    let mut first_idx: Option<usize> = None;
    let mut last_idx: Option<usize> = None;
    let mut max_gap: usize = 0;

    for (ci, c) in candidate.chars().enumerate() {
        if c == q_chars[qi] {
            if let Some(prev) = last_idx {
                let gap = ci - prev - 1;
                max_gap = max_gap.max(gap);
                if gap == 0 {
                    consecutive += 1;
                    bonus += 12 + consecutive * 6;
                } else {
                    consecutive = 0;
                    bonus -= (gap as i64 * 4).min(24);
                }
            } else {
                first_idx = Some(ci);
                if ci == 0 {
                    bonus += 40;
                }
            }
            last_idx = Some(ci);
            qi += 1;
            if qi == q_chars.len() {
                let span = last_idx.unwrap_or(0) - first_idx.unwrap_or(0) + 1;
                // Reject wildly scattered matches (e.g. "xingou" spanning across "weixinkaifazhegongju").
                if q_chars.len() >= 3 && (max_gap > 4 || span > q_chars.len() * 2 + 2) {
                    return None;
                }
                let length_penalty = ((candidate.chars().count() as i64) - (q_chars.len() as i64)).min(60);
                return Some((180 + bonus - length_penalty).max(10));
            }
        }
    }
    None
}

/// Returns true if two ASCII tokens are within edit distance 1 (substitution, insertion, or deletion).
fn within_one_edit_ascii(a: &[u8], b: &[u8]) -> bool {
    let la = a.len();
    let lb = b.len();
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let mut i = 0;
    let mut j = 0;
    let mut edits = 0;
    while i < la && j < lb {
        if a[i] == b[j] {
            i += 1;
            j += 1;
        } else {
            edits += 1;
            if edits > 1 {
                return false;
            }
            if la == lb {
                i += 1;
                j += 1;
            } else if la > lb {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    if i < la || j < lb {
        edits += 1;
    }
    edits <= 1
}

/// Tolerates a single-character typo (e.g. `xingou` -> `xiugou_tv`) on ASCII queries of length >= 5.
fn typo_token_score(query_lower: &str, text_lower: &str) -> Option<i64> {
    if query_lower.len() < 5 || !query_lower.is_ascii() {
        return None;
    }
    let q = query_lower.as_bytes();
    for token in text_lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() < 4 {
            continue;
        }
        let tb = token.as_bytes();
        // Match full token OR token prefix of the same length (e.g. "xingou" vs "xiugou" or "xiugoutv").
        if within_one_edit_ascii(q, tb) {
            return Some(320);
        }
        if tb.len() > q.len() && within_one_edit_ascii(q, &tb[..q.len()]) {
            return Some(270);
        }
    }
    None
}

pub fn score_entry(entry: &IndexedEntry, query_lower: &str, usage: Option<&UsageRecord>, pinned: bool) -> Option<i64> {
    if query_lower.is_empty() {
        let base = if pinned { 400 } else { 100 };
        let usage_boost = usage.map(|u| (u.count * 25).min(300)).unwrap_or(0);
        return Some(base + usage_boost);
    }

    let mut best: Option<i64> = None;
    let mut consider = |val: i64| {
        best = Some(best.map_or(val, |cur| cur.max(val)));
    };

    if entry.title_lower == query_lower {
        consider(1000);
    } else if entry.title_lower.starts_with(query_lower) {
        consider(820 - (entry.title_lower.len() as i64 - query_lower.len() as i64).min(80));
    } else if let Some(pos) = entry.title_lower.find(query_lower) {
        consider(640 - (pos as i64 * 4).min(120));
    }

    if !entry.pinyin_initials.is_empty() {
        if entry.pinyin_initials == query_lower {
            consider(860);
        } else if entry.pinyin_initials.starts_with(query_lower) {
            consider(720);
        } else if entry.pinyin_initials.contains(query_lower) {
            consider(520);
        }
    }

    if !entry.pinyin_full.is_empty() {
        if entry.pinyin_full == query_lower {
            consider(840);
        } else if entry.pinyin_full.starts_with(query_lower) {
            consider(700);
        } else if entry.pinyin_full.contains(query_lower) {
            consider(500);
        }
    }

    if entry.keywords_lower.contains(query_lower) {
        consider(460);
    }

    drop(consider);

    if best.is_none() {
        best = fuzzy_subsequence_score(query_lower, &entry.title_lower)
            .or_else(|| fuzzy_subsequence_score(query_lower, &entry.pinyin_full).map(|s| s - 30))
            .or_else(|| typo_token_score(query_lower, &entry.title_lower))
            .or_else(|| typo_token_score(query_lower, &entry.keywords_lower).map(|s| s - 40))
            .or_else(|| entry.subtitle_lower.contains(query_lower).then_some(180));
    }

    best.map(|score| {
        let usage_boost = usage.map(|u| (u.count * 18).min(240)).unwrap_or(0);
        let pin_boost = if pinned { 45 } else { 0 };
        score + usage_boost + pin_boost
    })
}

pub fn run_search(
    entries: &[IndexedEntry],
    dynamic_items: Vec<LaunchItem>,
    raw_query: &str,
    usage_map: &HashMap<String, UsageRecord>,
    pinned_ids: &HashSet<String>,
    limit: usize,
    request_id: u64,
    latest_request: &AtomicU64,
) -> Option<Vec<LaunchItem>> {
    let (scope, query) = parse_scope(raw_query);
    let query_lower = query.to_lowercase();
    let mut results: Vec<LaunchItem> = Vec::with_capacity(limit.min(64) + dynamic_items.len());

    for mut item in dynamic_items {
        if scope.matches(item.item_type) {
            item.pinned = pinned_ids.contains(&item.id);
            results.push(item);
        }
    }

    for (idx, entry) in entries.iter().enumerate() {
        if idx % 64 == 0 && latest_request.load(Ordering::Relaxed) != request_id {
            return None;
        }
        if !scope.matches(entry.item.item_type) {
            continue;
        }
        let pinned = pinned_ids.contains(&entry.item.id);
        let usage = usage_map.get(&entry.item.id);
        if let Some(score) = score_entry(entry, &query_lower, usage, pinned) {
            let mut item = entry.item.clone();
            item.score = score;
            item.pinned = pinned;
            results.push(item);
        }
    }

    if latest_request.load(Ordering::Relaxed) != request_id {
        return None;
    }

    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    results.truncate(limit.clamp(5, 100));
    Some(results)
}
