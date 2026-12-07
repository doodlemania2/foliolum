//! A small glob matcher for repo-relative paths: `**` matches any number of path segments
//! (including none), `*` and `?` match within one segment.

pub fn matches(pattern: &str, path: &str) -> bool {
    let p: Vec<&str> = pattern.split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    segments(&p, &s)
}

fn segments(p: &[&str], s: &[&str]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((&"**", rest)) => (0..=s.len()).any(|skip| segments(rest, &s[skip..])),
        Some((head, rest)) => match s.split_first() {
            Some((seg, tail)) => within(head.as_bytes(), seg.as_bytes()) && segments(rest, tail),
            None => false,
        },
    }
}

fn within(p: &[u8], s: &[u8]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((b'*', rest)) => (0..=s.len()).any(|skip| within(rest, &s[skip..])),
        Some((b'?', rest)) => !s.is_empty() && within(rest, &s[1..]),
        Some((c, rest)) => s.first() == Some(c) && within(rest, &s[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn double_star_spans_segments_and_may_be_empty() {
        assert!(matches("crates/foliolum-pub/src/**", "crates/foliolum-pub/src/a/b.rs"));
        assert!(matches("crates/**/*.rs", "crates/a/src/lib.rs"));
        assert!(matches("crates/**/lib.rs", "crates/lib.rs"));
        assert!(!matches("crates/foliolum-pub/src/**", "crates/foliolum-pub/tests/a.rs"));
    }

    #[test]
    fn single_star_stays_in_one_segment() {
        assert!(matches("crates/*/src/lib.rs", "crates/a/src/lib.rs"));
        assert!(!matches("crates/*/lib.rs", "crates/a/b/lib.rs"));
        assert!(matches("src/l?b.rs", "src/lib.rs"));
        assert!(!matches("src/*.rs", "src/a/b.rs"));
    }

    #[test]
    fn literal_must_match_whole_path() {
        assert!(matches("a/b.rs", "a/b.rs"));
        assert!(!matches("a/b.rs", "a/b.rs/c"));
        assert!(!matches("a/b.rs", "x/a/b.rs"));
    }
}
