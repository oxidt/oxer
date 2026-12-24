//! The Pebble language. See SPEC.md.

/// What a program did.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Everything it printed, including before an error.
    pub output: String,
    /// `line N: message` if it stopped with an error.
    pub error: Option<String>,
}

pub fn run(source: &str) -> Outcome {
    let _ = source;
    todo!()
}
