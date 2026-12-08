/// fzf-style fuzzy match: every whitespace-separated term of `query` must appear in `text`
/// as a subsequence (in order, gaps allowed). smart case: case-insensitive unless the query
/// contains an uppercase letter. returns sorted char indices of the matched characters in `text`.
/// an empty query matches everything.
pub fn fuzzy_match(query: &str, text: &str) -> Option<Vec<usize>> {
    let case_sensitive = query.chars().any(char::is_uppercase);
    let fold = |c: char| {
        if case_sensitive {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };

    let mut positions = Vec::new();
    for term in query.split_whitespace() {
        let mut chars = text.chars().map(fold).enumerate();
        for qc in term.chars().map(fold) {
            let (i, _) = chars.find(|&(_, c)| c == qc)?;
            positions.push(i);
        }
    }
    positions.sort_unstable();
    positions.dedup();
    Some(positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_matches_all() {
        assert_eq!(fuzzy_match("", "anything"), Some(vec![]));
        assert_eq!(fuzzy_match("   ", ""), Some(vec![]));
    }

    #[test]
    fn matches_subsequence() {
        assert_eq!(fuzzy_match("gt2", "GET / 200"), Some(vec![0, 2, 6]));
        assert_eq!(fuzzy_match("tg", "GET / 200"), None);
    }

    #[test]
    fn smart_case() {
        assert!(fuzzy_match("error", "ERROR: boom").is_some());
        assert!(fuzzy_match("Error", "ERROR: boom").is_none());
        assert!(fuzzy_match("ERR", "ERROR: boom").is_some());
    }

    #[test]
    fn every_term_must_match_in_any_order() {
        assert_eq!(fuzzy_match("200 get", "GET / 200"), Some(vec![0, 1, 2, 6, 7, 8]));
        assert!(fuzzy_match("get 404", "GET / 200").is_none());
    }

    #[test]
    fn indices_are_chars_not_bytes() {
        assert_eq!(fuzzy_match("łć", "zażółć"), Some(vec![4, 5]));
    }
}
