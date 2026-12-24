use std::collections::HashMap;

/// The `key = value` lines of `text`. The last one wins if a key is repeated.
pub(crate) fn parse(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (key, value) = line.split_once('=').unwrap();
            (key.trim().to_owned(), value.trim().to_owned())
        })
        .collect()
}

pub(crate) fn flag(value: &str) -> bool {
    match value {
        "yes" | "true" => true,
        "no" | "false" => false,
        _ => panic!("not a flag: {value}"),
    }
}

/// Seconds, such as `90` or `90s`, or minutes, such as `2m`.
pub(crate) fn seconds(value: &str) -> u32 {
    if let Some(minutes) = value.strip_suffix('m') {
        minutes.parse::<u32>().unwrap() * 60
    } else {
        value.strip_suffix('s').unwrap_or(value).parse().unwrap()
    }
}
