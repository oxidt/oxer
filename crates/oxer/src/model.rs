//! OpenAI Responses. Only the process running the loop holds the credentials.
use serde_json::{Value, json};
use std::pin::Pin;
use std::time::Duration;

pub const MAX_CALLS: usize = 100;

type Token = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

enum Auth {
    Key(String),
    Plan(Box<dyn Fn() -> Token + Send + Sync>),
}

pub struct Model {
    pub name: String,
    /// Reasoning effort, `high` unless changed.
    pub effort: String,
    auth: Auth,
    url: String,
    client: reqwest::Client,
}

impl Model {
    /// `url` is the Responses endpoint, e.g. `https://api.openai.com/v1/responses`.
    pub fn new(name: String, key: String, url: String) -> Result<Self, String> {
        Self::with(name, Auth::Key(key), url)
    }

    /// Use the person's ChatGPT plan. `token` is asked for a valid access
    /// token before every call, since they last an hour.
    pub fn plan<F>(
        name: String,
        token: impl Fn() -> F + Send + Sync + 'static,
        url: String,
    ) -> Result<Self, String>
    where
        F: Future<Output = Result<String, String>> + Send + 'static,
    {
        Self::with(name, Auth::Plan(Box::new(move || Box::pin(token()))), url)
    }

    fn with(name: String, auth: Auth, url: String) -> Result<Self, String> {
        Ok(Self {
            name,
            effort: "high".into(),
            auth,
            url,
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(600))
                .build()
                .map_err(|e| e.to_string())?,
        })
    }

    /// A call with the API key. On a plan, the loop adds the token.
    pub fn request(&self, body: &Value) -> reqwest::RequestBuilder {
        let request = self.client.post(&self.url).json(body);
        match &self.auth {
            Auth::Key(key) => request.bearer_auth(key),
            Auth::Plan(_) => request,
        }
    }

    /// The finished response to `body`. `run` is the same for each call of a
    /// run, which keeps them on one prompt cache.
    pub(crate) async fn call(&self, body: &Value, run: &str) -> Result<Value, Failure> {
        let mut body = body.clone();
        body["prompt_cache_key"] = run.into();
        let request = match &self.auth {
            Auth::Key(_) => self.request(&body),
            Auth::Plan(token) => {
                // Plan usage only streams, and wants functions in a namespace.
                body["stream"] = true.into();
                body["tools"] = json!([{
                    "type":"namespace", "name":"shell",
                    "description":"Run commands in the checkout.", "tools":body["tools"].take()
                }]);
                // Without the header, a plan's calls miss the cache.
                self.request(&body)
                    .bearer_auth(token().await.map_err(Failure::lasting)?)
                    .header("session_id", run)
            }
        };
        let response = request.send().await?;
        let status = response.status();
        if !status.is_success() {
            let after = response.headers().get("retry-after");
            let after = after.and_then(|v| v.to_str().ok()?.parse().ok());
            let body = response.json().await.unwrap_or_default();
            let reason = reason(&body);
            return Err(Failure {
                retry: if status.is_server_error() {
                    Retry::Soon
                } else if reason == RATE_LIMITED {
                    Retry::Limited(after.unwrap_or(0))
                } else {
                    Retry::Never
                },
                message: format!("Responses API returned {status}{reason}"),
                unauthorized: status == 401,
            });
        }
        match self.auth {
            Auth::Key(_) => Ok(response.json().await?),
            Auth::Plan(_) => finished(&response.text().await?),
        }
    }
}

/// The `reason` for too many calls or tokens in a short time. A used-up quota or
/// plan has another one, and waiting does not help there.
const RATE_LIMITED: &str = " (rate_limit_exceeded)";

/// Whether the same call may work later.
#[derive(Debug, PartialEq)]
pub(crate) enum Retry {
    Never,
    Soon,
    /// Once the rate limit allows it, after at least this many seconds.
    Limited(u64),
}

/// Why a call gave no response.
#[derive(Debug)]
pub(crate) struct Failure {
    pub message: String,
    pub unauthorized: bool,
    pub retry: Retry,
}

impl Failure {
    fn lasting(message: String) -> Self {
        Self {
            message,
            unauthorized: false,
            retry: Retry::Never,
        }
    }

    fn passing(message: String) -> Self {
        Self {
            retry: Retry::Soon,
            ..Self::lasting(message)
        }
    }
}

impl From<reqwest::Error> for Failure {
    fn from(e: reqwest::Error) -> Self {
        Self {
            // A call that ran out of time already took ten minutes.
            retry: if e.is_timeout() {
                Retry::Never
            } else {
                Retry::Soon
            },
            ..Self::lasting(e.to_string())
        }
    }
}

/// The response a complete event stream describes.
fn finished(stream: &str) -> Result<Value, Failure> {
    let mut items = Vec::new();
    for data in stream.lines().filter_map(|l| l.strip_prefix("data:")) {
        let Ok(mut event) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        match event["type"].as_str() {
            Some("response.output_item.done") => items.push(event["item"].take()),
            Some("response.completed" | "response.incomplete") => {
                let mut response = event["response"].take();
                // The final event may leave its output empty.
                if !items.is_empty() {
                    response["output"] = items.into();
                }
                return Ok(response);
            }
            Some("response.failed") => return Err(failed(&event["response"])),
            Some("error") => return Err(failed(&event)),
            _ => {}
        }
    }
    Err(Failure::passing("the response stream ended early".into()))
}

fn failed(event: &Value) -> Failure {
    let reason = reason(event);
    Failure {
        retry: match &*reason {
            " (server_error)" => Retry::Soon,
            RATE_LIMITED => Retry::Limited(0),
            _ => Retry::Never,
        },
        ..Failure::lasting(format!("response failed{reason}"))
    }
}

/// The provider's error code. Its message can quote part of the API key.
fn reason(body: &Value) -> String {
    [&body["error"]["code"], &body["code"]]
        .iter()
        .find_map(|v| v.as_str())
        .map(|code| format!(" ({code})"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_gives_its_items_or_its_error() {
        let stream = "event: response.output_item.done\n\
            data: {\"type\":\"response.output_item.done\",\"item\":{\"type\":\"message\"}}\n\n\
            data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\n";
        let response = finished(stream).unwrap();
        assert_eq!(response["status"], "completed");
        assert_eq!(response["output"], json!([{"type":"message"}]));

        let cut = stream.split("data: {\"type\":\"response.completed").next();
        assert_eq!(finished(cut.unwrap()).unwrap_err().retry, Retry::Soon);

        let failed = r#"data: {"type":"response.failed","response":{"error":{"code":"limit"}}}"#;
        let failure = finished(failed).unwrap_err();
        assert_eq!(failure.message, "response failed (limit)");
        assert_eq!(failure.retry, Retry::Never);

        let limited = failed.replace("limit", "rate_limit_exceeded");
        assert_eq!(finished(&limited).unwrap_err().retry, Retry::Limited(0));
    }
}
