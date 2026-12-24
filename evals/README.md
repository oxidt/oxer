# Evals

Small coding tasks that show whether a change to oxer makes it better or worse. They
call a real model, so they cost money or count towards your plan. CI does not run them.

```sh
cargo build --release && cp target/release/oxer /tmp/after
# Build the version to compare with and copy it to /tmp/before, then:
OXER_MODEL=... cargo run --example eval -- --runs 3 /tmp/before /tmp/after
```

`--task NAME` runs only that task and can be repeated. Four runs go at a time.

It prints one JSON line per run and a table at the end. Logs, answers and diffs are in
`target/evals`. Runs that end in an error of the provider or the setup are counted
apart, not as failures. Results vary from run to run, so do not read much into a
difference of one.

| Task | What it asks for |
|---|---|
| `duration` | Fix a failing test, and the rest of what the documentation promises |
| `wrap` | Add a function from a list of rules |
| `invoice` | Find several bugs across files from a bug report |
| `overlap` | Replace a slow algorithm without changing results |
| `settings` | Turn panics into errors |
| `pebble` | Implement a small language from a specification; by far the longest |

## Adding a task

A task is a folder with three things:

- `prompt.txt`: what oxer is asked to do
- `repo/`: the checkout it starts with, a crate without dependencies
- `check/check.rs`: tests that decide whether it passed. oxer never sees them: they are
  added as `tests/check.rs` after it finishes, and run in its sandbox

Make sure the check fails on `repo/` as it is and passes with a solution of your own.
Test only what the prompt or the files in `repo/` say.
