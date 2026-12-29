# oxer

A small coding agent in Rust. You give it a checkout and a task. The model works
through one bash tool, and every command it runs is offline and sandboxed.

An oxer is a wide fence in show jumping.

```sh
cargo install --git https://github.com/oxidt/oxer oxer-cli
oxer login
OXER_MODEL=gpt-6.3-astra oxer path/to/checkout "Fix the failing test in src/parse.rs"
```

It is early and works with OpenAI models only. It runs one task and exits; there
is no chat.

## What you need

- macOS, or Linux with [bubblewrap](https://github.com/containers/bubblewrap)
- A recent stable Rust to install it
- A ChatGPT plan or an OpenAI API key

Ubuntu 24.04 and later stop bubblewrap from creating user namespaces by default.
If `bwrap` fails with a permission error, that is the likely cause.

`OXER_EFFORT` sets the model's reasoning effort, such as `low` or `medium`. The
default is `high`.

### Check the result

```sh
oxer --check "cargo test" path/to/checkout "Fix the failing test in src/parse.rs"
```

oxer runs the check in the sandbox each time the model says it is done. If it fails,
the output goes back to the model, up to three times. If it still fails after that, the
run fails. A check is stopped after ten minutes and counts as failed. The model can edit the tests a
check runs, so read the diff all the same.

## Who pays

`oxer login` signs in with ChatGPT, and runs then count towards your plan. It
uses OpenAI's sign-in for
[open-source and locally run apps](https://developers.openai.com/siwc/token-sharing-open-source),
and lists the models you can put in `OXER_MODEL`. `oxer logout` ends it. The
tokens are in `~/.config/oxer`, readable by you only.

If `OPENAI_API_KEY` is set, oxer uses that key instead and OpenAI bills it.

## What the sandbox allows

| | |
|---|---|
| Network | None |
| Write | The checkout except its `.git`, and a private HOME and temp folder that are deleted afterwards |
| Read | The checkout, your Rust toolchains and system files. The rest of your home folder is hidden |
| Environment | Starts empty, so your API key never reaches a command |

Worth knowing before you run it:

- **The model can read the whole checkout**, including files like `.env`, and what
  it reads goes to OpenAI.
- **On macOS, system files and Homebrew stay readable.** Other users' folders,
  temp files and other volumes are hidden. On Linux only `/usr`, `/etc` and the
  system libraries are readable.
- **On macOS, a background process can outlive the run.** It stays in the sandbox,
  but can still change the checkout.
- **Be careful with Git repositories the model creates.** Their hooks and config run
  when you use Git inside them.
- **Changes land directly in your checkout.** Commit first, and read the diff
  before you run the code yourself.
- **Cargo is offline and starts with an empty cache.** Projects with dependencies
  build only if those are vendored in the checkout.
- **Git does not work inside a worktree**, because its git folder is elsewhere.

macOS uses `sandbox-exec` with the closed-by-default base policy from OpenAI
Codex. Linux uses bubblewrap with an empty root. A run stops after 100 model
calls. The model sees how many it has used, along with the size of its context
and the time.

## Output

Progress goes to stderr, followed by one JSON line with model calls, tokens and
time. The final answer goes to stdout.

## Use it as a library

The [`oxer`](crates/oxer) crate is the loop without the command, sign-in or
sandbox. Implement `Sandbox` to decide where commands run and `Reporter` to
receive progress and token counts, then call `oxer::run`. The
[`oxer-cli`](crates/oxer-cli) crate shows both.

## License

MIT. The macOS base policy, `crates/oxer-cli/src/seatbelt_base.sbpl`, comes from
OpenAI Codex under [Apache-2.0](crates/oxer-cli/LICENSE-APACHE); see
[NOTICE](crates/oxer-cli/NOTICE).
