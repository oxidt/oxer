use wrap::{truncate, wrap};

#[test]
fn fills_lines() {
    assert_eq!(wrap("the quick brown fox", 10), ["the quick", "brown fox"]);
    assert_eq!(wrap("aa bb cc", 5), ["aa bb", "cc"]);
    assert_eq!(wrap("aa bb cc", 4), ["aa", "bb", "cc"]);
    assert_eq!(wrap("a b c", 1), ["a", "b", "c"]);
}

#[test]
fn any_whitespace_separates() {
    assert_eq!(wrap("  a\t\tb\n\nc \u{2003} d ", 80), ["a b c d"]);
}

#[test]
fn nothing_to_wrap() {
    assert!(wrap("", 5).is_empty());
    assert!(wrap(" \n\t ", 5).is_empty());
}

#[test]
fn characters_not_bytes() {
    assert_eq!(wrap("äöü ßéè", 7), ["äöü ßéè"]);
    assert_eq!(wrap("äöüß", 2), ["äö", "üß"]);
}

#[test]
fn long_words() {
    assert_eq!(wrap("ab abcdefgh c", 4), ["ab", "abcd", "efgh", "c"]);
    assert_eq!(wrap("a abcdef g hi", 4), ["a", "abcd", "ef g", "hi"]);
    assert_eq!(wrap("abcdefghi", 4), ["abcd", "efgh", "i"]);
}

#[test]
fn truncate_is_unchanged() {
    assert_eq!(truncate("hello", 4), "hel…");
}
