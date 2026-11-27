//! Spaces: groups of tabs you switch between, each with its own wash of colour
//! behind the column. One always exists.

use serde::{Deserialize, Serialize};

/// How many washes there are: none, and eight colours.
pub const WASHES: u8 = 9;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Space {
    pub id: u64,
    pub name: String,
    pub wash: u8,
}

pub fn home() -> Space {
    Space { id: 1, name: "Home".to_owned(), wash: 0 }
}

pub fn next_id(spaces: &[Space]) -> u64 {
    spaces.iter().map(|s| s.id).max().unwrap_or(0) + 1
}

/// A new space takes the next wash round, so neighbours differ.
pub fn next_wash(spaces: &[Space]) -> u8 {
    spaces.last().map(|s| (s.wash % (WASHES - 1)) + 1).unwrap_or(0)
}

/// A name a person typed, made safe to show: trimmed, one line, not long.
pub fn clean_name(raw: &str) -> Option<String> {
    let name: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(24).collect();
    (!name.is_empty()).then_some(name)
}

/// What a saved session says about spaces, made usable: at least one space,
/// and a current one that exists.
pub fn repaired(mut spaces: Vec<Space>, current: u64) -> (Vec<Space>, u64) {
    if spaces.is_empty() {
        spaces.push(home());
    }
    let current = if spaces.iter().any(|s| s.id == current) { current } else { spaces[0].id };
    (spaces, current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_washes_move_on() {
        let mut s = vec![home()];
        assert_eq!(next_id(&s), 2);
        assert_eq!(next_wash(&s), 1);
        s.push(Space { id: 2, name: "Work".into(), wash: 8 });
        assert_eq!(next_wash(&s), 1, "washes wrap round, skipping none");
        assert_eq!(next_id(&s), 3);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Work   stuff \n").as_deref(), Some("Work stuff"));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(100)).unwrap().chars().count(), 24);
    }

    #[test]
    fn a_session_without_spaces_gets_home() {
        let (spaces, current) = repaired(vec![], 9);
        assert_eq!(spaces, vec![home()]);
        assert_eq!(current, 1);
    }

    #[test]
    fn a_missing_current_falls_back_to_the_first() {
        let (_, current) = repaired(vec![home(), Space { id: 5, name: "B".into(), wash: 2 }], 99);
        assert_eq!(current, 1);
        let (_, current) = repaired(vec![home(), Space { id: 5, name: "B".into(), wash: 2 }], 5);
        assert_eq!(current, 5);
    }
}
