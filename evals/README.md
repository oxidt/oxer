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

## When to change a default

Defaults are what every run gets: the instructions, the tool description, the output
limits, the effort. Change one only if the evals show that oxer then passes more often or
uses fewer tokens, and is worse on neither. Bug fixes do not need this.

- Run all tasks with `--runs 3` or more, and compare tokens task by task.
- If the difference is small, repeat the comparison. To see how much results vary by
  themselves, compare two copies of the same binary.
- `cached` is the part of `input` that came from the prompt cache, which is cheaper. A
  change that lowers `input` but loses the cache can still cost more.
- If there is no clear difference, leave the default as it is.
- Put the `all` lines of the table and the model's name in the commit message.

## Tasks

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
