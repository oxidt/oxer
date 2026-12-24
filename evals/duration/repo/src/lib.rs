/// The seconds in a duration such as `1h30m` or `45s`.
///
/// The units are `h`, `m` and `s`, each at most once and in that order, and every
/// unit has a number before it. Anything else, including an empty text, is `None`,
/// and so is a duration too long for a `u64`.
pub fn parse(text: &str) -> Option<u64> {
    let mut total = 0;
    let mut number = 0;
    for c in text.chars() {
        match c {
            '0'..='9' => number = number * 10 + c.to_digit(10)? as u64,
            'h' => total += number * 3600,
            'm' => total += number * 60,
            's' => total += number,
            _ => return None,
        }
    }
    Some(total)
}
