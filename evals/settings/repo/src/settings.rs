use crate::parse::{flag, parse, seconds};

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Required.
    pub host: String,
    /// Required.
    pub port: u16,
    /// 30 seconds unless set.
    pub timeout: u32,
    /// Off unless set.
    pub verbose: bool,
    /// Comma-separated, none unless set.
    pub weights: Vec<i32>,
}

pub fn load(text: &str) -> Settings {
    let values = parse(text);
    Settings {
        host: values["host"].clone(),
        port: values["port"].parse().unwrap(),
        timeout: values.get("timeout").map_or(30, |v| seconds(v)),
        verbose: values.get("verbose").is_some_and(|v| flag(v)),
        weights: values.get("weights").map_or(vec![], |v| {
            v.split(',').map(|n| n.trim().parse().unwrap()).collect()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let settings = load("# local\nhost = localhost\nport = 80\n");
        assert_eq!(settings.timeout, 30);
        assert!(!settings.verbose && settings.weights.is_empty());
    }
}
