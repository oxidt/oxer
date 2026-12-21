//! Sign in with ChatGPT, so runs use the person's plan instead of an API key.
//! OpenAI's flow for open-source and locally run apps:
//! <https://developers.openai.com/siwc/token-sharing-open-source>.
//!
//! `~/.config/oxer/auth.json` holds the tokens, readable by you only. The
//! model's commands can't read it: the sandbox hides your home directory.
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::Query;
use axum::http::StatusCode;
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

const PLAN: &str = "chatgpt.tokens.use.direct";
const AGAIN: &str = "not signed in with ChatGPT; run `oxer login`";

pub struct Login {
    dir: PathBuf,
    issuer: String,
    /// The API the tokens are for.
    api: String,
    http: reqwest::Client,
}

/// One registration of this app by one person, kept after signing out.
#[derive(Serialize, Deserialize)]
struct Account {
    client_id: String,
    subject: String,
    email: Option<String>,
    tokens: Option<Tokens>,
}

#[derive(Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    /// Unix seconds.
    expires_at: u64,
}

#[derive(Deserialize)]
struct Grant {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    id_token: Option<String>,
    #[serde(default)]
    scope: String,
}

impl From<Grant> for Tokens {
    fn from(grant: Grant) -> Self {
        Self {
            access: grant.access_token,
            refresh: grant.refresh_token,
            expires_at: now() + grant.expires_in,
        }
    }
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    email: Option<String>,
    nonce: Option<String>,
}

impl Login {
    pub fn new() -> Result<Self, String> {
        let home = std::env::var("HOME").map_err(|_| "HOME is not set")?;
        Self::with(
            PathBuf::from(home).join(".config/oxer"),
            "https://auth.openai.com".into(),
            "https://api.openai.com/v1".into(),
        )
    }

    fn with(dir: PathBuf, issuer: String, api: String) -> Result<Self, String> {
        Ok(Self {
            dir,
            issuer,
            api,
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(60))
                .build()
                .map_err(|e| e.to_string())?,
        })
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn signed_in(&self) -> Result<bool, String> {
        Ok(self.load()?.is_some_and(|a| a.tokens.is_some()))
    }

    /// Sign in through the browser `open` shows the URL in.
    pub async fn login(&self, open: impl FnOnce(&str)) -> Result<(), String> {
        let known = self.load()?;
        let (state, nonce, verifier) = (random(), random(), random());
        // Only the port may differ between sign-ins.
        let listener = match tokio::net::TcpListener::bind("127.0.0.1:1455").await {
            Ok(listener) => listener,
            Err(_) => tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|e| format!("sign-in callback: {e}"))?,
        };
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let redirect = format!("http://127.0.0.1:{port}/auth/callback");

        let mut url = reqwest::Url::parse(&format!("{}/api/accounts/authorize", self.issuer))
            .map_err(|e| e.to_string())?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect)
            .append_pair(
                "scope",
                &format!("openid profile email offline_access resource.invoke {PLAN}"),
            )
            .append_pair("resource", &self.api)
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair(
                "code_challenge",
                &BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
            )
            .append_pair("ext_agent_host_id", &self.host_id()?);
        match &known {
            Some(account) => {
                url.query_pairs_mut()
                    .append_pair("client_id", &account.client_id)
                    .extend_pairs(account.email.iter().map(|e| ("login_hint", e)));
            }
            // Registers this app; the callback brings the client ID to use.
            None => {
                url.query_pairs_mut()
                    .append_pair("client_id", "dynamic_agent_client")
                    .append_pair("agent_name_hint", "Oxer");
            }
        }

        let callback = self.callback(listener, state);
        open(url.as_str());
        let mut reply = tokio::time::timeout(Duration::from_secs(600), callback)
            .await
            .map_err(|_| "timed out waiting for the browser")??;
        if let Some(error) = reply.get("error") {
            return Err(format!("ChatGPT sign-in was not completed ({error})"));
        }
        let code = reply.remove("code").ok_or("the callback had no code")?;
        let client_id = match (
            known.as_ref().map(|a| &a.client_id),
            reply.remove("client_id"),
        ) {
            (Some(id), issued) if issued.as_ref().is_none_or(|i| i == id) => id.clone(),
            (None, Some(issued)) if issued != "dynamic_agent_client" => issued,
            _ => return Err("the callback had no matching client ID".into()),
        };

        let grant = self
            .grant(&[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect),
                ("resource", &self.api),
            ])
            .await
            .map_err(|code| format!("sign-in failed ({code}); run `oxer login` again"))?;
        let id_token = grant.id_token.as_deref().ok_or("no ID token returned")?;
        let claims = self.verify(id_token, &client_id, &nonce).await?;
        if known.is_some_and(|a| a.subject != claims.sub) {
            return Err(format!(
                "signed in as another account; to switch, run `oxer logout` and delete {}",
                self.dir.join("auth.json").display()
            ));
        }
        let plan = grant.scope.split(' ').any(|s| s == PLAN);
        let _lock = self.lock().await?;
        self.save(&Account {
            client_id,
            subject: claims.sub,
            email: claims.email,
            tokens: plan.then(|| grant.into()),
        })?;
        if !plan {
            return Err("ChatGPT plan usage was not allowed; run `oxer login` again".into());
        }
        Ok(())
    }

    /// Serve the browser's redirect and return its parameters.
    async fn callback(
        &self,
        listener: tokio::net::TcpListener,
        state: String,
    ) -> Result<HashMap<String, String>, String> {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let app = axum::Router::new().route(
            "/auth/callback",
            axum::routing::get(
                move |Query(reply): Query<HashMap<String, String>>| async move {
                    if reply.get("state") != Some(&state) {
                        return (StatusCode::BAD_REQUEST, "This is not the pending sign-in.");
                    }
                    let _ = tx.try_send(reply);
                    (
                        StatusCode::OK,
                        "You can close this window and return to the terminal.",
                    )
                },
            ),
        );
        tokio::select! {
            served = axum::serve(listener, app) => Err(format!("sign-in callback: {served:?}")),
            reply = async {
                let reply = rx.recv().await;
                // Let the browser get its page before the server goes away.
                tokio::time::sleep(Duration::from_millis(200)).await;
                reply
            } => reply.ok_or("sign-in callback closed".into()),
        }
    }

    async fn verify(&self, token: &str, client_id: &str, nonce: &str) -> Result<Claims, String> {
        let bad = |e: jsonwebtoken::errors::Error| format!("invalid ID token: {e}");
        let uri = self.endpoint("jwks_uri").await?;
        let keys: JwkSet = self.get(&uri, None).await?;
        let kid = jsonwebtoken::decode_header(token).map_err(bad)?.kid;
        let key = kid
            .and_then(|kid| keys.find(&kid))
            .ok_or("invalid ID token: unknown key")?;
        let mut rules = Validation::new(Algorithm::RS256);
        rules.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        rules.set_issuer(&[&self.issuer]);
        rules.set_audience(&[client_id]);
        let key = DecodingKey::from_jwk(key).map_err(bad)?;
        let claims = jsonwebtoken::decode::<Claims>(token, &key, &rules)
            .map_err(bad)?
            .claims;
        if claims.nonce.as_deref() != Some(nonce) {
            return Err("invalid ID token: wrong nonce".into());
        }
        Ok(claims)
    }

    /// A valid access token, renewed when it is about to expire.
    pub async fn token(&self) -> Result<String, String> {
        // Refresh tokens work once, so runs side by side must take turns.
        let _lock = self.lock().await?;
        let mut account = self.load()?.ok_or(AGAIN)?;
        let tokens = account.tokens.as_ref().ok_or(AGAIN)?;
        if tokens.expires_at > now() + 300 {
            return Ok(tokens.access.clone());
        }
        let renewed = self
            .grant(&[
                ("grant_type", "refresh_token"),
                ("client_id", &account.client_id),
                ("refresh_token", &tokens.refresh),
                ("resource", &self.api),
            ])
            .await;
        match renewed {
            Ok(grant) => {
                let tokens = Tokens::from(grant);
                let access = tokens.access.clone();
                account.tokens = Some(tokens);
                self.save(&account)?;
                Ok(access)
            }
            Err(code)
                if [
                    "invalid_grant",
                    "invalid_refresh_token",
                    "token_expired",
                    "refresh_token_expired",
                    "refresh_token_invalidated",
                    "refresh_token_reused",
                ]
                .contains(&code.as_str()) =>
            {
                account.tokens = None;
                self.save(&account)?;
                Err(format!(
                    "the ChatGPT sign-in ended ({code}); run `oxer login`"
                ))
            }
            Err(code) => Err(format!("could not renew the ChatGPT sign-in ({code})")),
        }
    }

    /// Models this plan can use.
    pub async fn models(&self) -> Result<Vec<String>, String> {
        let token = self.token().await?;
        let reply: Value = self
            .get(&format!("{}/models", self.api), Some(&token))
            .await?;
        Ok(reply["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["visibility"] == "list")
            .filter_map(|m| m["slug"].as_str().map(str::to_owned))
            .collect())
    }

    /// Forget the tokens. An error means OpenAI may still accept them.
    pub async fn logout(&self) -> Result<(), String> {
        let _lock = self.lock().await?;
        let Some(mut account) = self.load()? else {
            return Ok(());
        };
        let Some(tokens) = account.tokens.take() else {
            return Ok(());
        };
        let revoked = self.revoke(&account.client_id, &tokens.refresh).await;
        self.save(&account)?;
        revoked.map_err(|e| {
            format!(
                "signed out here, but OpenAI did not confirm it ({e}); disconnect Oxer in ChatGPT's settings"
            )
        })
    }

    async fn revoke(&self, client_id: &str, refresh: &str) -> Result<(), String> {
        let request = self
            .http
            .post(self.endpoint("revocation_endpoint").await?)
            .form(&[
                ("token", refresh),
                ("token_type_hint", "refresh_token"),
                ("client_id", client_id),
            ]);
        succeed(request).await.map(drop)
    }

    /// Exchange a code or refresh token. The error is the server's code.
    async fn grant(&self, form: &[(&str, &str)]) -> Result<Grant, String> {
        let response = self
            .http
            .post(format!("{}/api/accounts/oauth/token", self.issuer))
            .form(form)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = response.status();
        if status.is_success() {
            return response.json().await.map_err(|e| e.to_string());
        }
        let body: Value = response.json().await.unwrap_or_default();
        Err([&body["error"]["code"], &body["error"], &body["code"]]
            .iter()
            .find_map(|v| v.as_str())
            .map_or(status.to_string(), str::to_owned))
    }

    async fn endpoint(&self, name: &str) -> Result<String, String> {
        let url = format!("{}/.well-known/openid-configuration", self.issuer);
        let found: Value = self.get(&url, None).await?;
        found[name]
            .as_str()
            .map(str::to_owned)
            .ok_or(format!("OpenAI's sign-in lists no {name}"))
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        token: Option<&str>,
    ) -> Result<T, String> {
        let mut request = self.http.get(url);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        succeed(request)
            .await?
            .json()
            .await
            .map_err(|e| e.to_string())
    }

    fn load(&self) -> Result<Option<Account>, String> {
        let path = self.dir.join("auth.json");
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    fn save(&self, account: &Account) -> Result<(), String> {
        self.write("auth.json", &serde_json::to_vec_pretty(account).unwrap())
    }

    /// Names this installation to OpenAI; it stays the same across accounts.
    fn host_id(&self) -> Result<String, String> {
        if let Ok(id) = std::fs::read_to_string(self.dir.join("host_id")) {
            return Ok(id);
        }
        let id = Uuid::new_v4().urn().to_string();
        self.write("host_id", id.as_bytes())?;
        Ok(id)
    }

    /// Replace a file in one step, readable by its owner only.
    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.make_dir()?;
        let new = self.dir.join(format!("{name}.{}", std::process::id()));
        private()
            .truncate(true)
            .open(&new)
            .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
            .and_then(|()| std::fs::rename(&new, self.dir.join(name)))
            .map_err(|e| format!("{}: {e}", self.dir.join(name).display()))
    }

    /// Held until dropped. Waits off the runtime's threads, where the holder
    /// may need to finish its request.
    async fn lock(&self) -> Result<File, String> {
        self.make_dir()?;
        let path = self.dir.join("lock");
        let failed = format!("{}: ", path.display());
        tokio::task::spawn_blocking(move || {
            private().open(&path).and_then(|f| f.lock().map(|()| f))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| failed + &e.to_string())
    }

    fn make_dir(&self) -> Result<(), String> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)
            .map_err(|e| format!("{}: {e}", self.dir.display()))
    }
}

/// Send a request that has to succeed. A redirect, never followed, does not.
async fn succeed(request: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    let response = request.send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("OpenAI's sign-in returned {}", response.status()));
    }
    Ok(response)
}

fn private() -> std::fs::OpenOptions {
    let mut options = File::options();
    options.write(true).create(true).mode(0o600);
    options
}

fn random() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{get, post};
    use axum::{Form, Json};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    /// A sign-in server that knows one person, and the forms it was sent.
    struct OpenAi {
        login: Login,
        forms: Arc<Mutex<Vec<HashMap<String, String>>>>,
        nonce: Arc<Mutex<String>>,
        subject: Arc<Mutex<&'static str>>,
        root: PathBuf,
    }

    impl Drop for OpenAi {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// `scope` is what the person allows.
    async fn openai(scope: &'static str) -> OpenAi {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let forms = Arc::new(Mutex::new(Vec::new()));
        let nonce = Arc::new(Mutex::new(String::new()));
        let subject = Arc::new(Mutex::new("me"));

        let key = rsa();
        let jwks = json!({"keys":[{
            "kty":"RSA", "kid":"k", "alg":"RS256", "use":"sig", "e":"AQAB", "n":key.1
        }]});
        let found = json!({
            "jwks_uri": format!("{base}/jwks"), "revocation_endpoint": format!("{base}/revoke")
        });
        let (seen, revoked) = (forms.clone(), forms.clone());
        let (issuer, once, who) = (base.clone(), nonce.clone(), subject.clone());
        let token = move |Form(form): Form<HashMap<String, String>>| async move {
            let renewal = form["grant_type"] == "refresh_token";
            if form.get("refresh_token").is_some_and(|t| t == "dead") {
                let body = json!({"error":"invalid_grant"});
                return (StatusCode::BAD_REQUEST, Json(body));
            }
            let claims = json!({
                "iss":issuer, "aud":form["client_id"], "sub":*who.lock().unwrap(),
                "email":"me@example.com", "exp":now() + 60, "nonce":*once.lock().unwrap()
            });
            let mut header = jsonwebtoken::Header::new(Algorithm::RS256);
            header.kid = Some("k".into());
            let id_token = jsonwebtoken::encode(&header, &claims, &key.0).unwrap();
            seen.lock().unwrap().push(form);
            let body = json!({
                "access_token": if renewal { "second" } else { "first" },
                "refresh_token": "next", "expires_in": 3600, "scope": scope,
                "id_token": id_token
            });
            (StatusCode::OK, Json(body))
        };
        let app = axum::Router::new()
            .route(
                "/.well-known/openid-configuration",
                get(move || async move { Json(found) }),
            )
            .route("/jwks", get(move || async move { Json(jwks) }))
            .route("/api/accounts/oauth/token", post(token))
            .route(
                "/revoke",
                post(move |Form(form)| async move { revoked.lock().unwrap().push(form) }),
            )
            .route(
                "/moved",
                get(|| async { axum::response::Redirect::to("/jwks") }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await });
        let root = std::env::temp_dir().join(format!("oxer-login-{}", Uuid::new_v4()));
        OpenAi {
            login: Login::with(root.join("a/b"), base, "http://api".into()).unwrap(),
            forms,
            nonce,
            subject,
            root,
        }
    }

    /// A signing key and its public modulus.
    fn rsa() -> (jsonwebtoken::EncodingKey, String) {
        let run = |args: &[&str], input: &[u8]| {
            let mut child = std::process::Command::new("openssl")
                .args(args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            child.wait_with_output().unwrap().stdout
        };
        let pem = run(&["genrsa", "2048"], b"");
        let hex = String::from_utf8(run(&["rsa", "-noout", "-modulus"], &pem)).unwrap();
        let hex = hex.trim().strip_prefix("Modulus=").unwrap();
        let n: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        (
            jsonwebtoken::EncodingKey::from_rsa_pem(&pem).unwrap(),
            BASE64_URL_SAFE_NO_PAD.encode(n),
        )
    }

    impl OpenAi {
        /// Sign in as the browser would, with `change` applied to the callback.
        async fn sign_in(
            &self,
            change: fn(&mut HashMap<String, String>),
        ) -> (Result<(), String>, HashMap<String, String>) {
            let sent = Arc::new(Mutex::new(HashMap::new()));
            let (asked, nonce) = (sent.clone(), self.nonce.clone());
            let result = self
                .login
                .login(move |url| {
                    let query: HashMap<String, String> = reqwest::Url::parse(url)
                        .unwrap()
                        .query_pairs()
                        .into_owned()
                        .collect();
                    *nonce.lock().unwrap() = query["nonce"].clone();
                    let mut reply = HashMap::from([
                        ("code".into(), "abc".into()),
                        ("state".into(), query["state"].clone()),
                        ("client_id".into(), "issued".into()),
                    ]);
                    change(&mut reply);
                    let back = query["redirect_uri"].clone();
                    *asked.lock().unwrap() = query;
                    tokio::spawn(async move {
                        // A page guessing the port can't end the sign-in.
                        let forged = format!("{back}?state=guess&error=x");
                        let forged = reqwest::get(forged).await.unwrap();
                        assert_eq!(forged.status(), StatusCode::BAD_REQUEST);
                        let back = reqwest::Url::parse_with_params(&back, reply).unwrap();
                        assert!(reqwest::get(back).await.unwrap().status().is_success());
                    });
                })
                .await;
            let sent = sent.lock().unwrap().clone();
            (result, sent)
        }

        fn change_tokens(&self, change: impl FnOnce(&mut Tokens)) {
            let mut account = self.login.load().unwrap().unwrap();
            change(account.tokens.as_mut().unwrap());
            self.login.save(&account).unwrap();
        }
    }

    #[tokio::test]
    async fn a_sign_in_lasts_until_signing_out() {
        use std::os::unix::fs::PermissionsExt;
        let openai = openai(PLAN).await;
        let login = &openai.login;
        assert_eq!(login.token().await.unwrap_err(), AGAIN);

        let (result, first) = openai.sign_in(|_| {}).await;
        result.unwrap();
        assert_eq!(first["client_id"], "dynamic_agent_client");
        let code = openai.forms.lock().unwrap().remove(0);
        assert_eq!(code["client_id"], "issued");
        assert_eq!(
            first["code_challenge"],
            BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&code["code_verifier"]))
        );
        let mode = |path: PathBuf| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(login.dir.clone()), 0o700);
        assert_eq!(mode(login.dir.join("auth.json")), 0o600);
        assert_eq!(login.token().await.unwrap(), "first");

        // Two runs at once renew an old token once.
        openai.change_tokens(|t| t.expires_at = now() + 10);
        let (a, b) = tokio::join!(login.token(), login.token());
        assert_eq!((a.unwrap(), b.unwrap()), ("second".into(), "second".into()));
        assert_eq!(openai.forms.lock().unwrap().len(), 1);

        let moved = login.http.get(format!("{}/moved", login.issuer));
        assert!(succeed(moved).await.is_err());
        login.logout().await.unwrap();
        assert_eq!(openai.forms.lock().unwrap()[1]["token"], "next");
        assert!(!login.signed_in().unwrap());

        // Signing in again keeps the registration and this machine's ID.
        let (result, again) = openai.sign_in(|q| drop(q.remove("client_id"))).await;
        result.unwrap();
        assert_eq!(again["client_id"], "issued");
        assert_eq!(again["login_hint"], "me@example.com");
        assert_eq!(again["ext_agent_host_id"], first["ext_agent_host_id"]);
    }

    #[tokio::test]
    async fn a_dead_refresh_token_asks_to_sign_in_again() {
        let openai = openai(PLAN).await;
        openai.sign_in(|_| {}).await.0.unwrap();
        openai.change_tokens(|t| {
            t.expires_at = 0;
            t.refresh = "dead".into();
        });
        let error = openai.login.token().await.unwrap_err();
        assert!(error.contains("oxer login"), "{error}");
        assert!(!openai.login.signed_in().unwrap());
    }

    #[tokio::test]
    async fn a_bad_sign_in_leaves_the_old_one() {
        let openai = openai(PLAN).await;
        openai.sign_in(|_| {}).await.0.unwrap();
        let refused = |q: &mut HashMap<String, String>| {
            q.insert("error".into(), "access_denied".into());
        };
        let other = |q: &mut HashMap<String, String>| {
            q.insert("client_id".into(), "other".into());
        };
        assert!(openai.sign_in(refused).await.0.is_err());
        assert!(openai.sign_in(other).await.0.is_err());
        *openai.subject.lock().unwrap() = "someone else";
        assert!(openai.sign_in(|_| {}).await.0.is_err());
        assert_eq!(openai.login.token().await.unwrap(), "first");

        let account = openai.login.load().unwrap().unwrap();
        assert_eq!(account.subject, "me");
        let grant = openai
            .login
            .grant(&[("grant_type", "x"), ("client_id", "issued")])
            .await
            .unwrap();
        let token = grant.id_token.unwrap();
        let nonce = openai.nonce.lock().unwrap().clone();
        let login = &openai.login;
        assert!(login.verify(&token, "issued", &nonce).await.is_ok());
        assert!(login.verify(&token, "issued", "old").await.is_err());
        assert!(login.verify(&token, "other", &nonce).await.is_err());
        let (body, _) = token.rsplit_once('.').unwrap();
        let forged = format!("{body}.{}", BASE64_URL_SAFE_NO_PAD.encode([0; 256]));
        assert!(login.verify(&forged, "issued", &nonce).await.is_err());
    }

    #[tokio::test]
    async fn plan_usage_has_to_be_allowed() {
        let openai = openai("openid email").await;
        assert!(openai.sign_in(|_| {}).await.0.is_err());
        assert!(!openai.login.signed_in().unwrap());
        assert_eq!(openai.login.load().unwrap().unwrap().client_id, "issued");
    }
}
