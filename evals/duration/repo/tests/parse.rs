use duration::parse;

#[test]
fn reads_each_unit() {
    assert_eq!(parse("45s"), Some(45));
    assert_eq!(parse("2h"), Some(7200));
}

#[test]
fn adds_units() {
    assert_eq!(parse("1h30m"), Some(5400));
}
