//! `oxer [--check <command>] <checkout> <prompt>`: run the native agent loop on
//! a checkout. With a check, the run succeeds only once that command does.
//! Progress goes to stderr, then one JSON line with the run's cost and time;
//! the final answer goes to stdout.
//!
//! `oxer login` signs in with ChatGPT, so runs use that plan. A set
//! OPENAI_API_KEY comes first.
mod login;
mod sandbox;

use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use oxer::{Model, Reporter, Usage};
use serde_json::json;

#[derive(Default)]
struct Stderr {
    usage: Mutex<Usage>,
    calls: AtomicUsize,
}

impl Reporter for Stderr {
    async fn log(&self, lines: &[String]) {
        for line in lines {
            eprintln!("{line}");
        }
    }

    async fn usage(&self, usage: &Usage) {
        self.usage.lock().unwrap().record(usage);
        self.calls.fetch_add(1, Ordering::Relaxed);
    }

    fn unauthorized(&self) {
        eprintln!("oxer: OpenAI refused the API key or sign-in");
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("oxer: {e}");
            ExitCode::FAILURE
        }
    }
}

const RESPONSES: &str = "https://api.openai.com/v1/responses";

async fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let login = login::Login::new()?;
    let (dir, prompt, check) = match args.as_slice() {
        [command] if command == "login" => return sign_in(&login).await,
        [command] if command == "logout" => return login.logout().await,
        [flag, check, dir, prompt] if flag == "--check" => (dir, prompt, Some(check.as_str())),
        [dir, prompt] => (dir, prompt, None),
        _ => {
            return Err(
                "usage: oxer [--check <command>] <checkout> <prompt> | login | logout  \
                (env: OXER_MODEL, OXER_EFFORT, OPENAI_API_KEY unless signed in)"
                    .into(),
            );
        }
    };
    if check.is_some_and(|c| c.trim().is_empty()) {
        return Err("--check needs a command".into());
    }
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("{dir}: {e}"))?;
    // The model's commands can read the whole checkout.
    if login.signed_in()? && std::fs::canonicalize(login.dir()).is_ok_and(|d| d.starts_with(&dir)) {
        return Err(format!(
            "the checkout contains your sign-in ({}); pick a smaller one",
            login.dir().display()
        ));
    }
    let name = env("OXER_MODEL")?;
    let mut model = if let Ok(key) = env("OPENAI_API_KEY") {
        Model::new(name, key, RESPONSES.into())?
    } else if login.signed_in()? {
        eprintln!("oxer: using your ChatGPT plan");
        let login = Arc::new(login);
        let token = move || {
            let login = login.clone();
            async move { login.token().await }
        };
        Model::plan(name, token, RESPONSES.into())?
    } else {
        return Err("run `oxer login`, or set OPENAI_API_KEY".into());
    };
    if let Ok(effort) = env("OXER_EFFORT") {
        model.effort = effort;
    }
    let sandbox = sandbox::Confined::new(&dir)?;
    let report = Stderr::default();
    let start = Instant::now();
    let prompt = oxer::task_prompt(prompt);
    let result = oxer::run(&model, &sandbox, &report, &prompt, check).await;
    let usage = report.usage.lock().unwrap().clone();
    eprintln!(
        "{}",
        json!({
            "ok": result.is_ok(),
            "model": model.name,
            "model_calls": report.calls.load(Ordering::Relaxed),
            "input_tokens": usage.input_tokens,
            "cached_input_tokens": usage.cached_input_tokens,
            "output_tokens": usage.output_tokens,
            "cost_usd": usage.cost_usd,
            "wall_secs": start.elapsed().as_secs_f64(),
        })
    );
    println!("{}", result?);
    Ok(())
}

async fn sign_in(login: &login::Login) -> Result<(), String> {
    login
        .login(|url| {
            eprintln!("Continue with ChatGPT in your browser. If it does not open, visit:\n{url}");
            let open = if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            let _ = std::process::Command::new(open).arg(url).spawn();
        })
        .await?;
    eprintln!("Signed in. Runs now use your ChatGPT plan, unless OPENAI_API_KEY is set.");
    eprintln!(
        "Models for OXER_MODEL: {}",
        login.models().await?.join(", ")
    );
    eprintln!("Usage: https://chatgpt.com/settings/usage");
    Ok(())
}

fn env(name: &str) -> Result<String, String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or(format!("set {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::{Json, routing::post};
    use serde_json::Value;

    struct Plain;

    impl oxer::Sandbox for Plain {
        fn command(&self, argv: &[String]) -> Result<tokio::process::Command, String> {
            let mut cmd = tokio::process::Command::new(&argv[0]);
            cmd.args(&argv[1..]);
            Ok(cmd)
        }
    }

    #[tokio::test]
    async fn a_run_on_a_plan_streams_with_a_token_for_each_call() {
        let calls = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
        let seen = calls.clone();
        let reply = move |headers: HeaderMap, Json(body): Json<Value>| async move {
            let mut calls = seen.lock().unwrap();
            assert_eq!(
                headers["session_id"],
                body["prompt_cache_key"].as_str().unwrap()
            );
            calls.push((headers["authorization"].to_str().unwrap().into(), body));
            // The connection drops once.
            if calls.len() == 2 {
                return "data: {\"type\":\"response.created\"}\n\n".into();
            }
            let item = if calls.len() == 1 {
                json!({"type":"function_call","id":"x","call_id":"c","namespace":"shell",
                    "name":"bash","arguments":"{\"command\":\"echo hi\"}"})
            } else {
                json!({"type":"message","role":"assistant",
                    "content":[{"type":"output_text","text":"done"}]})
            };
            let done = json!({"type":"response.output_item.done","item":item});
            let end = json!({"type":"response.completed","response":{
                "status":"completed","output":[],"usage":{"input_tokens":5}}});
            format!("data: {done}\n\ndata: {end}\n\n")
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/responses", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/responses", post(reply));
        tokio::spawn(async move { axum::serve(listener, app).await });

        let asked = Arc::new(AtomicUsize::new(0));
        let token = move || {
            let n = asked.fetch_add(1, Ordering::Relaxed);
            async move { Ok(format!("t{n}")) }
        };
        let mut model = Model::plan("m".into(), token, url).unwrap();
        assert_eq!(model.effort, "high");
        model.effort = "low".into();
        let report = Stderr::default();
        let answer = oxer::run(&model, &Plain, &report, "task", None).await;
        assert_eq!(answer.unwrap(), "done");
        assert_eq!(report.usage.lock().unwrap().input_tokens, Some(10));

        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 3);
        assert_eq!((&*calls[0].0, &*calls[1].0), ("Bearer t0", "Bearer t1"));
        assert_eq!(calls[1].1, calls[2].1);
        let body = &calls[1].1;
        assert_eq!(body["prompt_cache_key"], calls[0].1["prompt_cache_key"]);
        assert_eq!(
            (&body["stream"], &body["store"]),
            (&true.into(), &false.into())
        );
        assert_eq!(body["tools"][0]["type"], "namespace");
        assert_eq!(body["tools"][0]["tools"][0]["name"], "bash");
        assert_eq!(body["input"][1]["namespace"], "shell");
        assert_eq!(body["reasoning"]["effort"], "low");
        let output = body["input"][2]["output"].as_str().unwrap();
        assert!(output.contains("hi"));
        assert!(output.contains("[model call 1 of 100, context 5 tokens, 0m "));
    }

    #[tokio::test]
    async fn a_rate_limit_is_waited_out_unless_it_lasts() {
        // The code and Retry-After of a 429, then how many calls a run makes.
        for (code, after, expected) in [
            ("rate_limit_exceeded", "3", 2),
            ("rate_limit_exceeded", "3600", 1),
            ("insufficient_quota", "3", 1),
        ] {
            let calls = Arc::new(AtomicUsize::new(0));
            let seen = calls.clone();
            let reply = move || async move {
                if seen.fetch_add(1, Ordering::Relaxed) == 0 {
                    let error = Json(json!({"error":{"code":code}}));
                    return Err((
                        StatusCode::TOO_MANY_REQUESTS,
                        [("retry-after", after)],
                        error,
                    ));
                }
                Ok(Json(
                    json!({"status":"completed","output":[{"type":"message",
                    "content":[{"type":"output_text","text":"done"}]}]}),
                ))
            };
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/responses", listener.local_addr().unwrap());
            let app = axum::Router::new().route("/responses", post(reply));
            tokio::spawn(async move { axum::serve(listener, app).await });

            let model = Model::new("m".into(), "k".into(), url).unwrap();
            let start = Instant::now();
            let answer = oxer::run(&model, &Plain, &Stderr::default(), "task", None).await;
            assert_eq!(calls.load(Ordering::Relaxed), expected);
            if expected == 2 {
                assert_eq!(answer.unwrap(), "done");
                assert!(start.elapsed().as_secs() >= 3);
            } else {
                assert!(answer.unwrap_err().contains(code));
            }
        }
    }

    #[tokio::test]
    async fn a_reminder_about_open_jobs_shows_the_calls_used() {
        let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen = calls.clone();
        let reply = move |Json(body): Json<Value>| async move {
            let mut calls = seen.lock().unwrap();
            calls.push(body);
            let bash = |args: Value| {
                json!({"type":"function_call","call_id":"c","name":"bash",
                    "arguments":args.to_string()})
            };
            let item = match calls.len() {
                1 => bash(json!({"command":"exec sleep 30","yield_ms":0})),
                3 => bash(json!({"job":1,"stop":true})),
                _ => json!({"type":"message","role":"assistant",
                    "content":[{"type":"output_text","text":"done"}]}),
            };
            Json(json!({"status":"completed","output":[item]}))
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/responses", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/responses", post(reply));
        tokio::spawn(async move { axum::serve(listener, app).await });

        let model = Model::new("m".into(), "k".into(), url).unwrap();
        let answer = oxer::run(&model, &Plain, &Stderr::default(), "task", None).await;
        assert_eq!(answer.unwrap(), "done");

        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 4);
        let reminder = calls[2]["input"].as_array().unwrap().last().unwrap();
        let text = reminder["content"].as_str().unwrap();
        assert!(text.contains("outstanding jobs") && text.contains("[model call 2 of 100, 0m "));
    }

    #[tokio::test]
    async fn a_failed_check_goes_back_to_the_model_until_it_passes() {
        // The file the check wants appears on the given answer, or never.
        for (fixed_on, expected) in [(Some(2), 2), (None, 4)] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("fixed");
            let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
            let (seen, made) = (calls.clone(), file.clone());
            let reply = move |Json(body): Json<Value>| async move {
                let mut calls = seen.lock().unwrap();
                calls.push(body);
                if Some(calls.len()) == fixed_on {
                    std::fs::write(&made, "").unwrap();
                }
                Json(
                    json!({"status":"completed","output":[{"type":"message","role":"assistant",
                    "content":[{"type":"output_text","text":format!("answer {}", calls.len())}]}]}),
                )
            };
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/responses", listener.local_addr().unwrap());
            let app = axum::Router::new().route("/responses", post(reply));
            tokio::spawn(async move { axum::serve(listener, app).await });

            let model = Model::new("m".into(), "k".into(), url).unwrap();
            let check = format!("echo looking; test -e '{}'", file.display());
            let answer = oxer::run(&model, &Plain, &Stderr::default(), "task", Some(&check)).await;

            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), expected);
            let first = calls[0]["input"][0]["content"].as_str().unwrap();
            assert!(first.starts_with("task") && first.ends_with(&check));
            let sent = calls[1]["input"].as_array().unwrap();
            let [.., output, note] = sent.as_slice() else {
                panic!("{sent:?}")
            };
            assert_eq!(
                (&output["role"], &note["role"]),
                (&json!("user"), &json!("developer"))
            );
            assert!(output["content"].as_str().unwrap().contains("looking"));
            assert!(
                note["content"]
                    .as_str()
                    .unwrap()
                    .contains("The check failed")
            );
            match fixed_on {
                Some(_) => assert_eq!(answer.unwrap(), "answer 2"),
                None => assert!(answer.unwrap_err().contains("still fails after 3 fixes")),
            }
        }
    }
}
