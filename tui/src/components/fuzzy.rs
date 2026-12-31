//! Shared ranked fuzzy matcher and match-index highlighter.
//!
//! Reused across searchable dropdowns, Quick Jump in Map View, and collection
//! filters so ranking and acronym matching feel identical everywhere in Spade.

/// Scores a single lowercased, non-empty token against lowercased `candidate`.
fn fuzzy_match_single(q: &str, cand: &str) -> Option<(i32, usize)> {
    if cand == q {
        return Some((10_000, 0));
    }
    if cand.starts_with(q) {
        let len_diff = cand.len().saturating_sub(q.len()) as i32;
        return Some((5_000 - len_diff.min(500), 0));
    }
    if let Some(pos) = cand.find(q) {
        let char_pos = cand[..pos].chars().count();
        return Some((2_500 - (char_pos as i32).min(500), char_pos));
    }

    // Word-boundary / ordered subsequence fuzzy match (e.g. "rwt" -> "Ruined Watchtower")
    let q_chars: Vec<char> = q.chars().collect();
    let c_chars: Vec<char> = cand.chars().collect();
    let mut qi = 0usize;
    let mut first_pos = None;
    let mut last_pos = 0usize;
    let mut boundary_hits = 0i32;
    let mut consecutive_hits = 0i32;
    let mut prev_match_idx: Option<usize> = None;

    for (ci, &ch) in c_chars.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        if ch == q_chars[qi] {
            if first_pos.is_none() {
                first_pos = Some(ci);
            }
            last_pos = ci;
            let is_boundary = ci == 0 || matches!(c_chars[ci - 1], ' ' | '_' | '-' | ':');
            if is_boundary {
                boundary_hits += 1;
            }
            if prev_match_idx.is_some_and(|p| p + 1 == ci) {
                consecutive_hits += 1;
            }
            prev_match_idx = Some(ci);
            qi += 1;
        }
    }

    if qi < q_chars.len() {
        return None;
    }

    let start = first_pos.unwrap_or(0);
    let span = last_pos.saturating_sub(start) as i32;
    let base = if boundary_hits >= 2 || boundary_hits as usize == q_chars.len() {
        1_200
    } else {
        400
    };
    let score = (base + boundary_hits * 120 + consecutive_hits * 60 - span * 4).max(50);
    Some((score, start))
}

/// Scores `candidate` against `query` (case-insensitive, supports multi-term AND queries).
/// Higher is better. Returns `None` when `query` does not match `candidate`.
pub fn fuzzy_match_score(query: &str, candidate: &str) -> Option<i32> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let cand = candidate.to_ascii_lowercase();
    if tokens.len() == 1 {
        return fuzzy_match_single(&tokens[0], &cand).map(|(score, _)| score);
    }

    // Fast path for exact/prefix/substring full-phrase match.
    let full_q = tokens.join(" ");
    if cand == full_q {
        return Some(10_000);
    }
    if cand.starts_with(&full_q) {
        let len_diff = cand.len().saturating_sub(full_q.len()) as i32;
        return Some(5_000 - len_diff.min(500));
    }
    if let Some(pos) = cand.find(&full_q) {
        return Some(3_000 - (cand[..pos].chars().count() as i32).min(500));
    }

    // Multi-term AND matching: every token must match independently (order-independent).
    let mut sum = 0i32;
    let mut in_order = true;
    let mut prev_pos: Option<usize> = None;
    for tok in &tokens {
        let (score, pos) = fuzzy_match_single(tok, &cand)?;
        sum += score;
        if prev_pos.is_some_and(|p| pos < p) {
            in_order = false;
        }
        prev_pos = Some(pos);
    }
    let avg = sum / tokens.len() as i32;
    let order_bonus = if in_order { 150 } else { 0 };
    Some(avg + order_bonus)
}

/// Scores a content-pointer item against `query` using its canonical ID and optional display label.
/// For multi-term queries, each token may match either the ID or the display label.
pub fn fuzzy_match_item(query: &str, primary_id: &str, display_label: Option<&str>) -> Option<i32> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let single_field = fuzzy_match_score(query, primary_id)
        .into_iter()
        .chain(display_label.and_then(|l| fuzzy_match_score(query, l)))
        .max();
    if tokens.len() == 1 {
        return single_field;
    }

    let mut sum = 0i32;
    for tok in &tokens {
        let tok_score = fuzzy_match_score(tok, primary_id)
            .into_iter()
            .chain(display_label.and_then(|l| fuzzy_match_score(tok, l)))
            .max()?;
        sum += tok_score;
    }
    let cross_field = (sum / tokens.len() as i32).saturating_sub(25);
    single_field.into_iter().chain(Some(cross_field)).max()
}

fn fuzzy_highlight_single(q: &str, cand_lc: &[char], cand_lc_str: &str) -> Vec<usize> {
    let q_chars: Vec<char> = q.chars().collect();
    if q_chars.is_empty() || q_chars.len() > cand_lc.len() {
        return Vec::new();
    }

    // Prefer contiguous substring highlight when present.
    if let Some(byte_pos) = cand_lc_str.find(q) {
        let start_char = cand_lc_str[..byte_pos].chars().count();
        return (start_char..(start_char + q_chars.len()).min(cand_lc.len())).collect();
    }

    // Prefer matching word-boundary characters (e.g. "hik" -> "heavy_iron_key").
    let mut boundary_indices = Vec::with_capacity(q_chars.len());
    let mut qi = 0usize;
    for (ci, &ch) in cand_lc.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        let is_boundary = ci == 0 || matches!(cand_lc[ci - 1], ' ' | '_' | '-' | ':');
        if is_boundary && ch == q_chars[qi] {
            boundary_indices.push(ci);
            qi += 1;
        }
    }
    if qi == q_chars.len() {
        return boundary_indices;
    }

    // Fallback: greedy ordered subsequence characters.
    let mut indices = Vec::with_capacity(q_chars.len());
    let mut qi = 0usize;
    for (ci, &ch) in cand_lc.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        if ch == q_chars[qi] {
            indices.push(ci);
            qi += 1;
        }
    }
    if qi == q_chars.len() {
        indices
    } else {
        Vec::new()
    }
}

/// Returns the sorted, deduplicated character indices in `candidate` matched by `query`.
pub fn fuzzy_highlight_indices(query: &str, candidate: &str) -> Vec<usize> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let cand_lc_str = candidate.to_ascii_lowercase();
    let cand_lc: Vec<char> = cand_lc_str.chars().collect();
    if tokens.len() == 1 {
        return fuzzy_highlight_single(&tokens[0], &cand_lc, &cand_lc_str);
    }

    let mut indices = Vec::new();
    for tok in &tokens {
        indices.extend(fuzzy_highlight_single(tok, &cand_lc, &cand_lc_str));
    }
    indices.sort_unstable();
    indices.dedup();
    indices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_beats_prefix_beats_substring_beats_subsequence() {
        let exact = fuzzy_match_score("iron", "iron").unwrap_or(0);
        let prefix = fuzzy_match_score("iron", "iron_key").unwrap_or(0);
        let substr = fuzzy_match_score("iron", "heavy_iron_key").unwrap_or(0);
        let subseq = fuzzy_match_score("hik", "heavy_iron_key").unwrap_or(0);
        assert!(exact > prefix);
        assert!(prefix > substr);
        assert!(substr > subseq);
        assert!(subseq > 0);
        assert!(fuzzy_match_score("zzz", "iron_key").is_none());
    }

    #[test]
    fn matches_item_id_or_display_label() {
        assert!(fuzzy_match_item("guard", "m_01", Some("Town Guard")).is_some());
        assert!(fuzzy_match_item("m_01", "m_01", Some("Town Guard")).is_some());
        assert!(fuzzy_match_item("dragon", "m_01", Some("Town Guard")).is_none());
    }

    #[test]
    fn multi_term_matching_and_highlighting() {
        assert!(fuzzy_match_score("ston br", "Old Stone Bridge").is_some());
        assert!(fuzzy_match_score("ston br", "old_stone_bridge").is_some());
        assert!(fuzzy_match_score("br ston", "Old Stone Bridge").is_some());
        assert!(fuzzy_match_score("ston br xyz", "Old Stone Bridge").is_none());
        assert!(
            fuzzy_match_item(
                "vale bridge",
                "starting_vale:old_stone_bridge",
                Some("Old Stone Bridge")
            )
            .is_some()
        );
        assert_eq!(
            fuzzy_highlight_indices("ston br", "Old Stone Bridge"),
            vec![4, 5, 6, 7, 10, 11]
        );
    }

    #[test]
    fn highlight_indices_handles_substring_and_acronym() {
        assert_eq!(fuzzy_highlight_indices("key", "iron_key"), vec![5, 6, 7]);
        assert_eq!(
            fuzzy_highlight_indices("hik", "heavy_iron_key"),
            vec![0, 6, 11]
        );
        assert_eq!(
            fuzzy_highlight_indices("rwt", "Ruined Watch Tower"),
            vec![0, 7, 13]
        );
        assert!(fuzzy_highlight_indices("xyz", "iron_key").is_empty());
    }
}
