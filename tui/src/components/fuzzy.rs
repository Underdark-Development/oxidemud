//! Shared ranked fuzzy matcher and match-index highlighter.
//!
//! Reused across searchable dropdowns, Quick Jump in Map View, and collection
//! filters so ranking and acronym matching feel identical everywhere in Spade.

/// Scores `candidate` against `query` (case-insensitive). Higher is better.
/// Returns `None` when `query` does not match `candidate`.
pub fn fuzzy_match_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let cand = candidate.to_ascii_lowercase();
    if cand == q {
        return Some(10_000);
    }
    if cand.starts_with(&q) {
        let len_diff = cand.len().saturating_sub(q.len()) as i32;
        return Some(5_000 - len_diff.min(500));
    }
    if let Some(pos) = cand.find(&q) {
        return Some(2_500 - (pos as i32).min(500));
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

    let span = last_pos.saturating_sub(first_pos.unwrap_or(0)) as i32;
    let base = if boundary_hits >= 2 || boundary_hits as usize == q_chars.len() {
        1_200
    } else {
        400
    };
    Some((base + boundary_hits * 120 + consecutive_hits * 60 - span * 4).max(50))
}

/// Scores a content-pointer item against `query` using its canonical ID and optional display label.
pub fn fuzzy_match_item(query: &str, primary_id: &str, display_label: Option<&str>) -> Option<i32> {
    let id_score = fuzzy_match_score(query, primary_id);
    let label_score = display_label.and_then(|l| fuzzy_match_score(query, l));
    id_score.into_iter().chain(label_score).max()
}

/// Returns the character indices in `candidate` matched by `query` for inline highlighting.
pub fn fuzzy_highlight_indices(query: &str, candidate: &str) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let cand_chars: Vec<char> = candidate.chars().collect();
    let cand_lc: Vec<char> = candidate.to_ascii_lowercase().chars().collect();
    let q_chars: Vec<char> = q.chars().collect();

    if q_chars.len() > cand_lc.len() {
        return Vec::new();
    }

    // Prefer contiguous substring highlight when present.
    let cand_lc_str: String = cand_lc.iter().collect();
    if let Some(byte_pos) = cand_lc_str.find(&q) {
        let start_char = cand_lc_str[..byte_pos].chars().count();
        return (start_char..(start_char + q_chars.len()).min(cand_chars.len())).collect();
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
