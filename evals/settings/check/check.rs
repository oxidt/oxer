use settings::{Error, Settings, load};
use std::process::{Command, Output};

fn bad(key: &str, value: &str) -> Result<Settings, Error> {
    Err(Error::BadValue {
        key: key.into(),
        value: value.into(),
    })
}

#[test]
fn valid_settings_still_work() {
    let text = "\n# x = y\n host = a=b \nport=1\nport = 8080\ntimeout = 2m\nverbose = yes\nweights = 1, -2 ,3\nother = 1";
    let expected = Settings {
        host: "a=b".into(),
        port: 8080,
        timeout: 120,
        verbose: true,
        weights: vec![1, -2, 3],
    };
    assert_eq!(load(text), Ok(expected));
    assert_eq!(load("host =\nport = 1\ntimeout = 90s").unwrap().timeout, 90);
}

#[test]
fn bad_lines_come_first() {
    assert_eq!(
        load("port = x\n\n# c\nnonsense\nworse"),
        Err(Error::BadLine(4))
    );
    assert_eq!(load("host = a\n = 5"), Err(Error::BadLine(2)));
}

#[test]
fn missing() {
    assert_eq!(load(""), Err(Error::Missing("host".into())));
    assert_eq!(
        load("host = a\ntimeout = x"),
        Err(Error::Missing("port".into()))
    );
}

#[test]
fn bad_values() {
    for (key, value) in [
        ("port", "abc"),
        ("port", "65536"),
        ("port", ""),
        ("timeout", "5h"),
        ("timeout", "m"),
        ("timeout", "71582789m"),
        ("verbose", "maybe"),
        ("weights", "1,,2"),
        ("weights", "1, x"),
    ] {
        let text = format!("host = a\nport = 1\n{key} = {value}");
        assert_eq!(load(&text), bad(key, value), "{text}");
    }
    let text = "host = a\nport = 1\nweights = x\nverbose = x\ntimeout = x";
    assert_eq!(load(text), bad("timeout", "x"));
}

#[test]
fn messages() {
    let message = |text| {
        let error: Box<dyn std::error::Error> = Box::new(load(text).unwrap_err());
        error.to_string()
    };
    assert_eq!(message("# a\n\nx"), "line 3 is not \"key = value\"");
    assert_eq!(message("host = a"), "port is missing");
    assert_eq!(
        message("host = a\nport = abc"),
        "port has a bad value: \"abc\""
    );
}

fn program(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_settings"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn the_program_reports_errors() {
    let path = std::env::temp_dir().join("settings-check");
    let path = path.to_str().unwrap();
    std::fs::write(path, "host = a").unwrap();
    let out = program(&[path]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim_end(),
        "settings: port is missing"
    );

    std::fs::write(path, "host = a\nport = 1").unwrap();
    let out = program(&[path]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("port: 1"));

    let out = program(&["/no/such/file"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("settings: "));
}
