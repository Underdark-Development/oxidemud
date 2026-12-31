/// Result of a trie-style object match.
pub enum TrieMatch<T> {
    None,
    One(T),
    /// Only returned for `all` / `all.X` queries.
    Many(Vec<T>),
}

/// Result of a simplified trie-style name match (no `N.` or `all.` object syntax).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameMatch<T> {
    None,
    One(T),
    /// Multiple candidates tied in the highest-priority matching tier.
    Ambiguous(Vec<T>),
}

/// Normalize `_` and `-` to spaces and collapse whitespace for name matching.
fn normalize_name(s: &str) -> String {
    s.to_ascii_lowercase()
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Simplified trie-style name matching over `(keys, item)` pairs.
///
/// Each item may supply multiple searchable keys (e.g. `[id, display_name]`).
/// Match priority (highest to lowest):
///   1. Exact full match
///   2. Full name prefix match
///   3. Exact word match (splitting on whitespace, `_`, and `-`)
///   4. Word prefix match
///
/// Only the highest non-empty tier is returned: a single match yields
/// [`NameMatch::One`], while two or more ties yield [`NameMatch::Ambiguous`].
pub fn trie_match_name<K, S, T, I>(query: &str, items: I) -> NameMatch<T>
where
    K: AsRef<[S]>,
    S: AsRef<str>,
    I: IntoIterator<Item = (K, T)>,
{
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return NameMatch::None;
    }

    let q_lower = trimmed.to_lowercase();
    let q_norm = normalize_name(trimmed);

    let mut exact_full: Vec<T> = Vec::new();
    let mut prefix_full: Vec<T> = Vec::new();
    let mut exact_word: Vec<T> = Vec::new();
    let mut prefix_word: Vec<T> = Vec::new();

    for (keys, item) in items {
        let mut best_tier: u8 = u8::MAX;
        for key in keys.as_ref() {
            let key_str = key.as_ref();
            let key_lower = key_str.to_lowercase();
            let key_norm = normalize_name(key_str);

            if key_lower == q_lower || key_norm == q_norm {
                best_tier = 1;
                break;
            }
            if best_tier > 2 && (key_lower.starts_with(&q_lower) || key_norm.starts_with(&q_norm)) {
                best_tier = 2;
                continue;
            }
            if best_tier > 3 {
                for word in key_lower.split(|c: char| c.is_whitespace() || c == '_' || c == '-') {
                    if word.is_empty() {
                        continue;
                    }
                    if word == q_lower {
                        best_tier = 3;
                        break;
                    } else if best_tier > 4 && word.starts_with(&q_lower) {
                        best_tier = 4;
                    }
                }
            }
        }
        match best_tier {
            1 => exact_full.push(item),
            2 => prefix_full.push(item),
            3 => exact_word.push(item),
            4 => prefix_word.push(item),
            _ => {}
        }
    }

    for tier in [exact_full, prefix_full, exact_word, prefix_word] {
        if !tier.is_empty() {
            let mut iter = tier.into_iter();
            if tier_is_single(&iter)
                && let Some(one) = iter.next()
            {
                return NameMatch::One(one);
            }
            return NameMatch::Ambiguous(iter.collect());
        }
    }

    NameMatch::None
}

fn tier_is_single<T>(iter: &std::vec::IntoIter<T>) -> bool {
    iter.len() == 1
}

/// Trie-style MUD object matching over `(name, item)` pairs.
///
/// Input syntax:
/// - `"gob"`      — first item whose name starts with "gob" (exact match wins)
/// - `"2.gob"`    — second item whose name starts with "gob"
/// - `"all.gob"`  — all items whose name starts with "gob"
/// - `"all"`      — all items
///
/// Match priority (highest to lowest):
///   1. Exact full name:   `"goblin guard"` matches `"goblin guard"`
///   2. Full name prefix:  `"gob"`          matches `"goblin guard"`
///   3. Word exact:        `"guard"`        matches `"goblin guard"`
///   4. Word prefix:       `"gua"`          matches `"goblin guard"`
pub fn trie_match<S, T, I>(input: &str, items: I) -> TrieMatch<T>
where
    S: AsRef<str>,
    I: IntoIterator<Item = (S, T)>,
{
    if input.is_empty() {
        return TrieMatch::None;
    }

    let (index, query) = parse_input(input);
    let query_lower = query.to_lowercase();

    let mut exact_full: Vec<T> = Vec::new();
    let mut prefix_full: Vec<T> = Vec::new();
    let mut exact_word: Vec<T> = Vec::new();
    let mut prefix_word: Vec<T> = Vec::new();

    for (name, item) in items {
        if query_lower.is_empty() {
            exact_full.push(item);
            continue;
        }
        let name_lower = name.as_ref().to_lowercase();
        if name_lower == query_lower {
            exact_full.push(item);
        } else if name_lower.starts_with(&query_lower) {
            prefix_full.push(item);
        } else {
            // Check word-level matches: exact word beats prefix word
            let mut word_tier = 0u8; // 0=none, 1=prefix, 2=exact
            for word in name_lower.split_whitespace() {
                if word == query_lower {
                    word_tier = 2;
                    break;
                } else if word.starts_with(&query_lower) {
                    word_tier = 1;
                }
            }
            match word_tier {
                2 => exact_word.push(item),
                1 => prefix_word.push(item),
                _ => {}
            }
        }
    }

    exact_full.extend(prefix_full);
    exact_full.extend(exact_word);
    exact_full.extend(prefix_word);
    let mut candidates = exact_full;

    match index {
        Index::All => {
            if candidates.is_empty() {
                TrieMatch::None
            } else {
                TrieMatch::Many(candidates)
            }
        }
        Index::Nth(n) => {
            if n == 0 || n > candidates.len() {
                TrieMatch::None
            } else {
                TrieMatch::One(candidates.remove(n - 1))
            }
        }
        Index::First => {
            if candidates.is_empty() {
                TrieMatch::None
            } else {
                TrieMatch::One(candidates.remove(0))
            }
        }
    }
}

enum Index {
    First,
    Nth(usize),
    All,
}

fn parse_input(input: &str) -> (Index, &str) {
    let lower = input.to_lowercase();

    if lower == "all" {
        return (Index::All, "");
    }
    if lower.starts_with("all.") {
        return (Index::All, &input[4..]);
    }
    if let Some(dot) = input.find('.')
        && let Ok(n) = input[..dot].parse::<usize>()
    {
        return (Index::Nth(n), &input[dot + 1..]);
    }
    (Index::First, input)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<'a>(items: &'a [&'a str]) -> Vec<(&'a str, &'a str)> {
        items.iter().map(|&s| (s, s)).collect()
    }

    #[test]
    fn exact_match() {
        let items = names(&["goblin", "golem", "rat"]);
        let TrieMatch::One(v) = trie_match("goblin", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin");
    }

    #[test]
    fn prefix_match() {
        let items = names(&["rat", "goblin", "golem"]);
        let TrieMatch::One(v) = trie_match("go", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin");
    }

    #[test]
    fn exact_beats_prefix() {
        let items = names(&["goblin", "golem"]);
        let TrieMatch::One(v) = trie_match("golem", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "golem");
    }

    #[test]
    fn word_exact_match() {
        let items = names(&["goblin guard", "goblin shaman"]);
        let TrieMatch::One(v) = trie_match("guard", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin guard");
    }

    #[test]
    fn word_prefix_match() {
        let items = names(&["goblin guard", "goblin shaman"]);
        let TrieMatch::One(v) = trie_match("gua", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin guard");
    }

    #[test]
    fn full_prefix_beats_word_exact() {
        // "gob" is a full-name prefix of both; "goblin" is a word exact of "goblin guard"
        // but full prefix should rank above word exact
        let items = names(&["goblin guard", "goblin"]);
        let TrieMatch::One(v) = trie_match("goblin", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin");
    }

    #[test]
    fn nth_match() {
        let items = names(&["goblin", "goblin", "rat"]);
        let TrieMatch::One(v) = trie_match("2.goblin", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin");
    }

    #[test]
    fn nth_word_match() {
        let items = names(&["goblin guard", "goblin guard", "goblin shaman"]);
        let TrieMatch::One(v) = trie_match("2.guard", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "goblin guard");
    }

    #[test]
    fn nth_out_of_range() {
        let items = names(&["goblin"]);
        assert!(matches!(trie_match("2.goblin", items), TrieMatch::None));
    }

    #[test]
    fn all_prefix() {
        let items = names(&["goblin", "golem", "rat"]);
        let TrieMatch::Many(vs) = trie_match("all.go", items) else {
            panic!("expected Many");
        };
        assert_eq!(vs, vec!["goblin", "golem"]);
    }

    #[test]
    fn all_word() {
        let items = names(&["goblin guard", "goblin shaman", "rat"]);
        let TrieMatch::Many(vs) = trie_match("all.goblin", items) else {
            panic!("expected Many");
        };
        assert_eq!(vs.len(), 2);
    }

    #[test]
    fn all_bare() {
        let items = names(&["goblin", "rat"]);
        let TrieMatch::Many(vs) = trie_match("all", items) else {
            panic!("expected Many");
        };
        assert_eq!(vs.len(), 2);
    }

    #[test]
    fn no_match() {
        let items = names(&["goblin"]);
        assert!(matches!(trie_match("dragon", items), TrieMatch::None));
    }

    #[test]
    fn empty_input() {
        let items = names(&["goblin"]);
        assert!(matches!(trie_match("", items), TrieMatch::None));
    }

    #[test]
    fn case_insensitive() {
        let items = names(&["Goblin Guard"]);
        let TrieMatch::One(v) = trie_match("GUARD", items) else {
            panic!("expected One");
        };
        assert_eq!(v, "Goblin Guard");
    }

    #[test]
    fn name_match_exact_beats_prefix() {
        let items = vec![
            (["elf", "Elf"], "elf"),
            (["half_elf", "Half-Elf"], "half_elf"),
        ];
        assert_eq!(trie_match_name("elf", items), NameMatch::One("elf"));
    }

    #[test]
    fn name_match_unique_prefixes() {
        let races = vec![
            (["human", "Human"], "human"),
            (["halfling", "Halfling"], "halfling"),
            (["dwarf", "Dwarf"], "dwarf"),
            (["elf", "Elf"], "elf"),
        ];
        assert_eq!(trie_match_name("half", races), NameMatch::One("halfling"));

        let classes = vec![
            (["warrior", "Warrior"], "warrior"),
            (["sorcerer", "Sorcerer"], "sorcerer"),
            (["rogue", "Rogue"], "rogue"),
        ];
        assert_eq!(trie_match_name("sorc", classes), NameMatch::One("sorcerer"));
    }

    #[test]
    fn name_match_ambiguous_within_tier() {
        let races = vec![
            (["halfling", "Halfling"], "halfling"),
            (["human", "Human"], "human"),
            (["elf", "Elf"], "elf"),
        ];
        assert_eq!(
            trie_match_name("h", races),
            NameMatch::Ambiguous(vec!["halfling", "human"])
        );
    }

    #[test]
    fn name_match_normalizes_separators_and_dedupes_keys() {
        let items = vec![
            (["half_elf", "Half-Elf"], "half_elf"),
            (["wood_elf", "Wood Elf"], "wood_elf"),
        ];
        assert_eq!(
            trie_match_name("half elf", items.clone()),
            NameMatch::One("half_elf")
        );
        assert_eq!(
            trie_match_name("half-elf", items),
            NameMatch::One("half_elf")
        );
    }

    #[test]
    fn name_match_word_exact_and_prefix() {
        let skills = vec![
            (["power_strike", "Power Strike"], "power_strike"),
            (["shield_bash", "Shield Bash"], "shield_bash"),
        ];
        assert_eq!(
            trie_match_name("strike", skills.clone()),
            NameMatch::One("power_strike")
        );
        assert_eq!(
            trie_match_name("str", skills.clone()),
            NameMatch::One("power_strike")
        );
        assert_eq!(trie_match_name("ba", skills), NameMatch::One("shield_bash"));
    }

    #[test]
    fn name_match_full_prefix_beats_word_exact() {
        let items = vec![
            (["divine_magic", "Divine Magic"], "divine_magic"),
            (["div", "Div"], "div"),
            (["holy_divine", "Holy Divine"], "holy_divine"),
        ];
        assert_eq!(trie_match_name("div", items), NameMatch::One("div"));
    }

    #[test]
    fn name_match_empty_and_miss() {
        let items = vec![(["human", "Human"], "human")];
        assert_eq!(trie_match_name("", items.clone()), NameMatch::None);
        assert_eq!(trie_match_name("   ", items.clone()), NameMatch::None);
        assert_eq!(trie_match_name("dragon", items), NameMatch::None);
    }
}
