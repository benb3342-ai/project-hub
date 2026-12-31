//! Finding work item keys, such as WEB-12, and people, such as @Ada Lovelace, in text.

use std::collections::BTreeSet;

/// The numbers of a project's work items that some text mentions.
pub fn mentioned_numbers(text: &str, key: &str) -> BTreeSet<i64> {
    let marker = format!("{key}-");
    text.match_indices(&marker)
        .filter(|(start, _)| !text[..*start].ends_with(|c: char| c.is_alphanumeric() || c == '-'))
        .filter_map(|(start, _)| {
            let rest = &text[start + marker.len()..];
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            let ends_cleanly = !rest[end..].starts_with(char::is_alphanumeric);
            rest[..end].parse().ok().filter(|_| ends_cleanly)
        })
        .collect()
}

/// Branch names are usually lower case, and often put a word and a dash first, as in fix-web-12.
pub fn mentioned_in_branch(branch: &str, key: &str) -> BTreeSet<i64> {
    let words: Vec<&str> = branch.split(|c: char| !c.is_alphanumeric()).collect();
    words.windows(2).filter(|pair| pair[0].eq_ignore_ascii_case(key)).filter_map(|pair| pair[1].parse().ok()).collect()
}

/// The people that some text mentions, as an @ followed by their full name in any case.
/// Where one name starts with another, as in Sam and Sam Smith, the longest that fits counts.
/// People who share a name are all included, because the text can't tell them apart.
pub fn mentioned_people(text: &str, people: &[(i64, String)]) -> BTreeSet<i64> {
    let text = text.to_lowercase();
    let people: Vec<(i64, String)> = people.iter().map(|(id, name)| (*id, name.to_lowercase())).collect();
    let mut found = BTreeSet::new();
    for (start, _) in text.match_indices('@') {
        // Leave email addresses alone.
        if text[..start].ends_with(char::is_alphanumeric) {
            continue;
        }
        let rest = &text[start + 1..];
        let fits = |name: &str| rest.strip_prefix(name).is_some_and(|after| !after.starts_with(char::is_alphanumeric));
        let longest = people.iter().map(|(_, name)| name).filter(|name| fits(name)).max_by_key(|name| name.len());
        found.extend(people.iter().filter(|(_, name)| Some(name) == longest).map(|(id, _)| *id));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_must_be_whole_keys() {
        let text = "WEB-1, (WEB-22) and WEB-3. Not XWEB-4, A-WEB-5, WEB-6a, WEB- or OPS-7. é WEB-8é WEB-1";
        assert_eq!(Vec::from_iter(mentioned_numbers(text, "WEB")), [1, 3, 22]);
    }

    #[test]
    fn people_are_mentioned_by_their_whole_name() {
        let people = [(1, "Sam"), (2, "Sam Smith"), (3, "Zoë O'Neil"), (4, "Zoë O'Neil"), (5, "Al")];
        let people = people.map(|(id, name)| (id, name.to_owned()));
        for (text, expected) in [
            ("@Sam can you look?", vec![1]),
            ("(@sam smith), please", vec![2]),
            ("Ask @Sam Smithson", vec![1]),
            ("@ZOË O'NEIL!", vec![3, 4]),
            ("@Al and @Sam", vec![1, 5]),
            ("sam@al, @Alan, @ Al, Sam", vec![]),
        ] {
            assert_eq!(Vec::from_iter(mentioned_people(text, &people)), expected, "{text}");
        }
    }

    #[test]
    fn branches_can_mention_keys_in_any_case() {
        for branch in ["web-12-fix-login", "feature/WEB-12", "fix-web-12", "web_12"] {
            assert_eq!(Vec::from_iter(mentioned_in_branch(branch, "WEB")), [12], "{branch}");
        }
        for branch in ["main", "myweb-12", "web-12a", "web"] {
            assert!(mentioned_in_branch(branch, "WEB").is_empty(), "{branch}");
        }
    }
}
