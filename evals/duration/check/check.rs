use duration::parse;

#[test]
fn valid() {
    for (text, secs) in [
        ("45s", 45),
        ("2h", 7200),
        ("1h30m", 5400),
        ("1h2m3s", 3723),
        ("1h3s", 3603),
        ("0s", 0),
        ("007m", 420),
        ("18446744073709551615s", u64::MAX),
    ] {
        assert_eq!(parse(text), Some(secs), "{text}");
    }
}

#[test]
fn incomplete() {
    for text in ["", "90", "1h30", "h", "1hm", "m5"] {
        assert_eq!(parse(text), None, "{text}");
    }
}

#[test]
fn order_and_repeats() {
    for text in ["30m1h", "1s1m", "1h1h", "1m2m", "1h1m1h"] {
        assert_eq!(parse(text), None, "{text}");
    }
}

#[test]
fn other_characters() {
    for text in ["1d", "-1h", "1h 30m", " 1h", "1.5h", "1H", "٣s"] {
        assert_eq!(parse(text), None, "{text}");
    }
}

#[test]
fn too_long() {
    for text in [
        "18446744073709551616s",
        "18446744073709551615h",
        "18446744073709551615m",
        "1h18446744073709551615s",
        "99999999999999999999999999s",
    ] {
        assert_eq!(parse(text), None, "{text}");
    }
}
