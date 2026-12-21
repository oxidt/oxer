//! The native agent loop. A model drives one bash tool; each command runs as
//! a job in a sandbox the caller provides, and progress and usage go to a
//! reporter the caller provides.
mod model;
mod native;
mod output;
pub mod stop;
mod usage;

pub use model::{MAX_CALLS, Model};
pub use native::{Reporter, Sandbox, run};
pub use usage::Usage;

/// The task prompt, asking the agent to follow the repository's own instructions.
pub fn task_prompt(prompt: &str) -> String {
    format!(
        "Read AGENTS.md or CLAUDE.md if present and follow the repository instructions.\n{prompt}"
    )
}
