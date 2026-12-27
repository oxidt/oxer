//! Runs oxer on the tasks in `evals/` and checks its work. See evals/README.md.
#[path = "../src/sandbox.rs"]
mod sandbox;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use oxer::Sandbox;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

const EVALS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals");
const RESULTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/evals");
const RUN_TIME: Duration = Duration::from_secs(30 * 60);
const CHECK_TIME: Duration = Duration::from_secs(3 * 60);
const PARALLEL: usize = 4;

#[tokio::main]
async fn main() -> Result<(), String> {
    let mut runs = 1;
    let mut tasks = Vec::new();
    let mut binaries = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--runs" => runs = value()?.parse().map_err(|_| "--runs needs a number")?,
            "--task" => tasks.push(value()?),
            _ => binaries.push(fs::canonicalize(&arg).map_err(|e| format!("{arg}: {e}"))?),
        }
    }
    if binaries.is_empty() {
        return Err("usage: eval [--runs N] [--task NAME]... <oxer binary>...".into());
    }
    if tasks.is_empty() {
        for entry in fs::read_dir(EVALS).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.path().join("prompt.txt").exists() {
                tasks.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        tasks.sort();
    }

    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let results = Path::new(RESULTS).join(now.unwrap().as_secs().to_string());
    let slots = Arc::new(Semaphore::new(PARALLEL));
    let mut set = JoinSet::new();
    // Binaries take turns, so a slow hour at the provider hits them alike.
    for n in 1..=runs {
        for task in &tasks {
            for binary in &binaries {
                let (task, binary, slots) = (task.clone(), binary.clone(), slots.clone());
                let out = results.join(format!("{task}-{}-{n}", label(&binary)));
                set.spawn(async move {
                    let _slot = slots.acquire_owned().await.unwrap();
                    let row = run(&task, &binary, &out).await;
                    row.unwrap_or_else(
                        |e| json!({"task":task,"oxer":label(&binary),"result":"error","note":e}),
                    )
                });
            }
        }
    }
    let mut rows = Vec::new();
    while let Some(row) = set.join_next().await {
        let row = row.map_err(|e| e.to_string())?;
        println!("{row}");
        rows.push(row);
    }
    fs::create_dir_all(&results).map_err(|e| e.to_string())?;
    let lines: String = rows.iter().map(|r| format!("{r}\n")).collect();
    fs::write(results.join("results.jsonl"), lines).map_err(|e| e.to_string())?;

    println!(
        "\n{:<10} {:<16} {:>6} {:>7} {:>6} {:>9} {:>9} {:>8} {:>6}",
        "task", "oxer", "passed", "errors", "calls", "input", "cached", "output", "secs"
    );
    for task in tasks.iter().map(String::as_str).chain(["all"]) {
        for binary in &binaries {
            summary(&rows, task, &label(binary));
        }
    }
    println!("\nMedians per run. Logs and diffs: {}", results.display());
    Ok(())
}

fn label(binary: &Path) -> String {
    binary.file_name().unwrap().to_string_lossy().into_owned()
}

/// One line of the table. Runs that ended in an error of the provider or of the
/// setup say nothing about oxer and are only counted.
fn summary(rows: &[Value], task: &str, oxer: &str) {
    let rows: Vec<_> = rows
        .iter()
        .filter(|r| r["oxer"] == oxer && (task == "all" || r["task"] == task))
        .collect();
    let valid: Vec<_> = rows.iter().filter(|r| r["result"] != "error").collect();
    let passed = valid.iter().filter(|r| r["result"] == "pass").count();
    let median = |key: &str| {
        let mut values: Vec<_> = valid.iter().filter_map(|r| r[key].as_f64()).collect();
        values.sort_by(f64::total_cmp);
        match values.len() {
            0 => "-".into(),
            n => format!("{:.0}", (values[(n - 1) / 2] + values[n / 2]) / 2.0),
        }
    };
    println!(
        "{task:<10} {oxer:<16} {:>6} {:>7} {:>6} {:>9} {:>9} {:>8} {:>6}",
        format!("{passed}/{}", valid.len()),
        rows.len() - valid.len(),
        median("model_calls"),
        median("input_tokens"),
        median("cached_input_tokens"),
        median("output_tokens"),
        median("wall_secs"),
    );
}

/// Give a copy of the task to oxer, then check what it did.
async fn run(task: &str, binary: &Path, out: &Path) -> Result<Value, String> {
    let io = |e: std::io::Error| e.to_string();
    let source = Path::new(EVALS).join(task);
    let prompt =
        fs::read_to_string(source.join("prompt.txt")).map_err(|e| format!("{task}: {e}"))?;
    let temp = tempfile::Builder::new()
        .prefix("oxer-eval-")
        .tempdir()
        .map_err(io)?;
    let dir = fs::canonicalize(temp.path()).map_err(io)?;
    copy(&source.join("repo"), &dir).map_err(io)?;
    fs::write(dir.join(".gitignore"), "/target\n").map_err(io)?;
    git(&dir, &["init", "-q"]).await?;
    git(&dir, &["add", "-A"]).await?;
    git(&dir, &["commit", "-q", "-m", "start"]).await?;

    fs::create_dir_all(out).map_err(io)?;
    let log = out.join("oxer.log");
    let mut child = Command::new(binary)
        .arg(&dir)
        .arg(prompt.trim())
        .stdin(Stdio::null())
        .stdout(File::create(out.join("answer.txt")).map_err(io)?)
        .stderr(File::create(&log).map_err(io)?)
        .kill_on_drop(true)
        .spawn()
        .map_err(io)?;
    let in_time = timeout(RUN_TIME, child.wait()).await.is_ok();
    if !in_time {
        child.kill().await.map_err(io)?;
    }

    let log = String::from_utf8_lossy(&fs::read(log).map_err(io)?).into_owned();
    let mut row = log
        .lines()
        .rev()
        .find_map(|l| {
            serde_json::from_str::<Value>(l)
                .ok()
                .filter(Value::is_object)
        })
        .unwrap_or(json!({}));
    let ok = row["ok"] == true;
    let error = log.lines().rev().find_map(|l| l.strip_prefix("oxer: "));
    row["task"] = task.into();
    row["oxer"] = label(binary).into();
    if !in_time {
        row["note"] = "out of time".into();
    } else if !ok {
        let error = error.unwrap_or("oxer stopped without a result");
        row["note"] = error.into();
        // Running out of calls is oxer's own doing.
        if !error.contains("call limit") {
            row["result"] = "error".into();
            return Ok(row);
        }
    }

    git(&dir, &["add", "-A"]).await?;
    let diff = git(&dir, &["diff", "--cached"]).await?;
    fs::write(out.join("changes.diff"), diff).map_err(io)?;
    let passed = check(&source, &dir, &out.join("check.log")).await?;
    row["result"] = if passed { "pass" } else { "fail" }.into();
    Ok(row)
}

/// Run the task's hidden tests on the checkout, in oxer's sandbox, since they
/// run code the model wrote.
async fn check(source: &Path, dir: &Path, log: &Path) -> Result<bool, String> {
    let io = |e: std::io::Error| e.to_string();
    fs::copy(source.join("repo/Cargo.toml"), dir.join("Cargo.toml")).map_err(io)?;
    copy(&source.join("check"), &dir.join("tests")).map_err(io)?;
    let sandbox = sandbox::Confined::new(dir)?;
    let script = "exec cargo test --test check 2>&1".to_owned();
    let mut child = sandbox
        .command(&["bash".into(), "-c".into(), script])?
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(File::create(log).map_err(io)?)
        .kill_on_drop(true)
        .spawn()
        .map_err(io)?;
    match timeout(CHECK_TIME, child.wait()).await {
        Ok(status) => Ok(status.map_err(io)?.success()),
        Err(_) => {
            sandbox.stop(&mut child).await.map_err(io)?;
            Ok(false)
        }
    }
}

async fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(["-c", "user.name=eval", "-c", "user.email=eval@localhost"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .await
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(out.stdout)
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let path: PathBuf = entry?.path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}
