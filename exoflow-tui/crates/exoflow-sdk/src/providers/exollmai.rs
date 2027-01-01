//! ExoLlmAI v1 discovery. Only trust capabilities the service advertises.
use super::*;
use crate::config::advertised_window;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use std::fmt;
use zeroize::Zeroizing;

pub const LOCAL: &str = "http://127.0.0.1:20087";
const CHAT: &str = "/v1/chat/completions";

#[derive(Debug)]
pub enum DiscoveryError {
    Unauthorized,
    MissingCredential,
    Other(SdkError),
}
impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => f.write_str("ExoLlmAI requires a valid API key (401)"),
            Self::MissingCredential => f.write_str("ExoLlmAI credential missing"),
            Self::Other(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for DiscoveryError {}
impl From<SdkError> for DiscoveryError {
    fn from(e: SdkError) -> Self {
        Self::Other(e)
    }
}
type Discovery<T> = std::result::Result<T, DiscoveryError>;

pub fn saved_urls() -> Result<Vec<String>> {
    connections::saved_urls()
}

fn stored(scope: &str) -> Result<Option<HeaderValue>> {
    let Some(secret) = vault::load(scope)? else {
        return Ok(None);
    };
    let secret = Zeroizing::new(secret);
    let mut header = HeaderValue::from_str(&secret)
        .map_err(|_| SdkError::new("Invalid saved provider credential"))?;
    header.set_sensitive(true);
    Ok(Some(header))
}
fn remember(scope: String, key: HeaderValue) -> Result<()> {
    let value = key
        .to_str()
        .map_err(|_| SdkError::new("Invalid provider credential"))?;
    vault::save(&scope, value)
}
fn forget(scope: &str, rejected: &HeaderValue) -> Result<()> {
    if let Ok(value) = rejected.to_str() {
        vault::forget(scope, value)?;
    }
    Ok(())
}

pub fn base_url(p: &Provider) -> Option<&str> {
    if p.protocol != Protocol::Chat || !p.name.starts_with("exollmai-") {
        return None;
    }
    p.endpoint.strip_suffix(CHAT)
}
/// A one-shot reply binds an entered key to the waiting HTTP request.
/// The SDK never passes the key through provider messages or tool output.
pub struct LoginRequest {
    pub custom: bool,
    pub base: String,
    pub rejected: bool,
    pub reply: tokio::sync::oneshot::Sender<String>,
}
pub type LoginHandler = std::sync::Arc<dyn Fn(LoginRequest) + Send + Sync>;

fn missing_env(p: &Provider) -> bool {
    p.key_env
        .as_ref()
        .is_some_and(|name| std::env::var(name).map_or(true, |s| s.trim().is_empty()))
}
fn credential_scope(p: &Provider) -> String {
    if base_url(p).is_none() {
        // Custom entries have individual credentials even if several accounts
        // share a server. A protocol change must never repurpose a secret.
        return format!(
            "custom\n{:?}\n{}\n{}\n{}\n{}",
            p.protocol,
            p.endpoint,
            p.name,
            p.model,
            p.key_env.as_deref().unwrap_or_default()
        );
    }
    // A replacement for a rejected environment credential must not override
    // a different account configured at this endpoint.
    match &p.key_env {
        Some(name) => format!("{}\n{name}", p.endpoint),
        None => p.endpoint.clone(),
    }
}
pub fn needs_key(p: &Provider) -> bool {
    base_url(p).is_some()
        && (p.session_auth || missing_env(p))
        && matches!(stored(&credential_scope(p)), Ok(None))
}
pub(super) fn session_header(p: &Provider) -> Result<Option<HeaderValue>> {
    let header = stored(&credential_scope(p))?;
    if p.session_auth && header.is_none() {
        return Err(SdkError::new(
            "Provider needs an API key. Reconnect using /models.",
        ));
    }
    Ok(header)
}

pub(super) struct Validation {
    pub initial: Option<HeaderValue>,
    pub confirmed: std::sync::Arc<std::sync::OnceLock<HeaderValue>>,
}

pub(super) fn key_header(p: &Provider, secret: &str) -> Result<HeaderValue> {
    if p.protocol != Protocol::Anthropic {
        return bearer(secret).map_err(|e| SdkError::new(e.to_string()));
    }
    let secret = secret.trim();
    if secret.is_empty() || secret.len() > 4096 || !secret.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(SdkError::new("Invalid provider credential"));
    }
    let mut header =
        HeaderValue::from_str(secret).map_err(|_| SdkError::new("Invalid provider credential"))?;
    header.set_sensitive(true);
    Ok(header)
}

pub(super) fn save_confirmed(p: &Provider, header: &HeaderValue) -> Result<()> {
    remember(credential_scope(p), header.clone())
}

// Only retry a rejected HTTP POST before decoding any response bytes. Model
// validation stages its key until the stream and profile checks both pass.
pub(super) async fn send_chat<F: Future<Output = reqwest::Result<reqwest::Response>>>(
    p: &Provider,
    client: &reqwest::Client,
    body: &Value,
    options: &GatewayOptions,
    mut validation: Option<Validation>,
    mut send: impl FnMut(reqwest::RequestBuilder) -> F,
) -> Result<reqwest::Response> {
    let base = base_url(p);
    let scope = credential_scope(p);
    let mut manual = validation.as_mut().and_then(|v| v.initial.take());
    let mut saved = if manual.is_none() {
        stored(&scope)?
    } else {
        None
    };
    let mut ask = manual.is_none() && saved.is_none() && (p.session_auth || missing_env(p));
    let mut rejected = false;
    let mut prompts = 0;
    loop {
        if options.signal.is_cancelled() {
            return Err(SdkError::new("Request cancelled"));
        }
        if ask {
            let Some(handler) = &options.exollmai_login else {
                return Err(SdkError::new(
                    "Provider requires a valid API key. Reconnect using /models.",
                ));
            };
            if prompts >= 3 {
                return Err(SdkError::new(
                    "Provider rejected three keys. Check the server and reconnect using /models.",
                ));
            }
            prompts += 1;
            let (reply, rx) = tokio::sync::oneshot::channel();
            handler(LoginRequest {
                custom: base.is_none(),
                base: base.unwrap_or(&p.endpoint).into(),
                reply,
                rejected,
            });
            let entered = tokio::select! {
                biased;
                _ = options.signal.cancelled()=>return Err(SdkError::new("Login cancelled")),
                result = rx=>Zeroizing::new(result.map_err(|_|SdkError::new("Login cancelled"))?),
            };
            manual = Some(key_header(p, &entered)?);
        }
        let key = manual.as_ref().or(saved.as_ref());
        let request = p.inference_request(client, body, key)?;
        let response = tokio::select! {
            biased;
            _=options.signal.cancelled()=>return Err(SdkError::new("Request cancelled")),
            result=send(request)=>result?,
        };
        if response.status() != reqwest::StatusCode::UNAUTHORIZED {
            if response.status().is_success()
                && let Some(key) = manual
            {
                if let Some(v) = validation {
                    let _ = v.confirmed.set(key);
                } else {
                    remember(scope, key)?;
                }
            }
            return Ok(response);
        }
        rejected = key.is_some() || p.key_env.is_some();
        if let Some(key) = saved.take() {
            forget(&scope, &key)?;
        }
        ask = true;
    }
}

fn bearer(key: &str) -> Discovery<HeaderValue> {
    let key = key.trim();
    if key.is_empty() {
        return Err(DiscoveryError::MissingCredential);
    }
    if key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(SdkError::new("Invalid API key format").into());
    }
    let mut header = HeaderValue::from_str(&format!("Bearer {key}"))
        .map_err(|_| SdkError::new("Invalid API key format"))?;
    header.set_sensitive(true);
    Ok(header)
}

/// Save an entry selected from a successful v1 discovery. Catalog discovery
/// verifies connectivity. The first real user request exercises generation.
pub fn save_discovered(profile: Provider) -> Result<()> {
    profile.validate()?;
    if base_url(&profile).is_none() {
        return Err(SdkError::new("Expected an ExoLlmAI chat profile"));
    }
    save_registration(profile, &Default::default(), None)
}

pub async fn discover(base: &str, key_env: Option<String>) -> Discovery<Vec<Provider>> {
    fetch(base, key_env, None, reqwest::RequestBuilder::send).await
}

/// Validate a newly entered credential before making it available to inference.
pub async fn discover_with_key(base: &str, key: String) -> Discovery<Vec<Provider>> {
    let header = bearer(&key)?;
    drop(key);
    fetch(base, None, Some(header), reqwest::RequestBuilder::send).await
}

/// Hold a validated credential until the waiting UI accepts the response.
/// Dropping a cancelled attempt discards its header, even after HTTP success.
#[derive(Default)]
pub struct PendingLogin(std::sync::OnceLock<(String, HeaderValue)>);
impl PendingLogin {
    pub async fn verify(
        &self,
        base: &str,
        env: Option<String>,
        key: String,
    ) -> Discovery<Vec<Provider>> {
        let header = bearer(&key)?;
        drop(key);
        fetch_with(
            base,
            env,
            Some(header),
            reqwest::RequestBuilder::send,
            |scope, key| {
                self.0
                    .set((scope, key))
                    .map_err(|_| SdkError::new("Login attempt already completed"))
            },
        )
        .await
    }

    pub fn accept(&self, models: &[Provider]) -> Result<()> {
        if let Some((scope, key)) = self.0.get() {
            if models.first().is_none_or(|p| credential_scope(p) != *scope) {
                return Err(SdkError::new("Provider changed during login"));
            }
            remember(scope.clone(), key.clone())?;
        }
        connections::save_server(models)
    }
}

async fn fetch<F: Future<Output = reqwest::Result<reqwest::Response>>>(
    base: &str,
    key_env: Option<String>,
    input: Option<HeaderValue>,
    send: impl FnOnce(reqwest::RequestBuilder) -> F,
) -> Discovery<Vec<Provider>> {
    fetch_with(base, key_env, input, send, remember).await
}

async fn fetch_with<F: Future<Output = reqwest::Result<reqwest::Response>>>(
    base: &str,
    key_env: Option<String>,
    input: Option<HeaderValue>,
    send: impl FnOnce(reqwest::RequestBuilder) -> F,
    save: impl FnOnce(String, HeaderValue) -> Result<()>,
) -> Discovery<Vec<Provider>> {
    let url = validated_endpoint(base)?;
    let base = url.as_str().trim_end_matches('/');
    let base = base.strip_suffix("/v1").unwrap_or(base);
    let endpoint = format!("{base}{CHAT}");
    let new_login = input.is_some();
    let mut profile = Provider {
        name: "exollmai-auto".into(),
        display_name: None,
        endpoint,
        model: "auto".into(),
        protocol: Protocol::Chat,
        session_auth: false,
        key_env,
        tools: false,
        context: None,
        effort: vec![],
    };
    profile.validate()?;
    let key = match input {
        Some(key) => Some(key),
        None => stored(&credential_scope(&profile))?,
    };
    profile.session_auth = key.is_some() && profile.key_env.is_none();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(SdkError::from)?;
    let mut req = client.get(format!("{base}/v1/models"));
    if let Some(value) = &key {
        req = req.header(AUTHORIZATION, value.clone());
    } else if let Some(name) = &profile.key_env {
        let value = std::env::var(name).map_err(|_| DiscoveryError::MissingCredential)?;
        req = req.header(AUTHORIZATION, bearer(&value)?);
    }
    let response = send(req).await.map_err(SdkError::from)?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        if let Some(rejected) = key {
            forget(&credential_scope(&profile), &rejected)?;
        }
        return Err(DiscoveryError::Unauthorized);
    }
    let endpoint = credential_scope(&profile);
    let models = read_catalog(response, profile).await?;
    if new_login && let Some(header) = key {
        save(endpoint, header)?;
    }
    Ok(models)
}

async fn read_catalog(mut response: reqwest::Response, profile: Provider) -> Result<Vec<Provider>> {
    if !response.status().is_success() {
        return Err(SdkError::new(format!(
            "Model discovery failed ({})",
            response.status()
        )));
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if data.len() + chunk.len() > 1024 * 1024 {
            return Err(SdkError::new("ExoLlmAI model catalog exceeds 1 MiB"));
        }
        data.extend_from_slice(&chunk);
    }
    let models = catalog(&serde_json::from_slice(&data)?, profile)?;
    Ok(assign_names(models, &installed()))
}

/// Query only the selected model, without prompting for credentials or
/// spending a chat request. Missing or invalid metadata leaves the current
/// conservative budget intact. Fusion has no stable underlying model ID.
pub async fn discover_window(p: &Provider) -> Option<usize> {
    lookup_window(p, reqwest::RequestBuilder::send).await
}

async fn lookup_window<F: Future<Output = reqwest::Result<reqwest::Response>>>(
    p: &Provider,
    send: impl FnOnce(reqwest::RequestBuilder) -> F,
) -> Option<usize> {
    p.validate().ok()?;
    let base = base_url(p)?;
    let (platform, id) = p.model.split_once('/')?;
    if p.context.is_some() || platform.is_empty() || matches!(id, "" | "." | "..") {
        return None;
    }
    // get_model queries by raw model_id. Encode the whole ID as a single
    // path segment even when the upstream model itself contains slashes.
    let mut url = validated_endpoint(&format!("{base}/v1/models")).ok()?;
    url.path_segments_mut().ok()?.push(id);
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .ok()?;
    let mut request = client.get(url);
    if let Some(header) = session_header(p).ok()? {
        request = request.header(AUTHORIZATION, header);
    } else if let Some(name) = &p.key_env {
        let key = Zeroizing::new(std::env::var(name).ok()?);
        request = request.header(AUTHORIZATION, bearer(&key).ok()?);
    }
    let mut response = send(request).await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len().saturating_add(chunk.len()) > 64 * 1024 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    let document: Value = serde_json::from_slice(&data).ok()?;
    // The v1 list can omit the context window entirely. The detail route
    // in ExoLlmAI's server/src/routes.rs returns the camelCase DB model.
    let model = &document["model"];
    // Different providers can share a model_id. The service returns the
    // first database match, so its platform has to match our pinned route.
    if model["platform"] != platform
        || model["enabled"] == false
        || model
            .get("modelId")
            .or_else(|| model.get("model_id"))?
            .as_str()?
            != id
    {
        return None;
    }
    advertised_window(model)
}

fn catalog(v: &Value, profile: Provider) -> Result<Vec<Provider>> {
    let mut result = Vec::new();
    let Some(rows) = v["data"].as_array() else {
        return Err(SdkError::new("Expected a v1 model catalog"));
    };
    let any_tools = rows.iter().any(|v| v["supports_tools"] == true);
    let fusion = rows
        .iter()
        .any(|r| r["id"] == "00-auto-fusion" && r["owned_by"] == "exollmai");
    for m in rows.iter().take(512) {
        let Some(id) = m["id"].as_str() else { continue };
        if fusion && id == "auto" {
            continue;
        }
        let mut p = profile.clone();
        p.model = id.into();
        p.display_name = m["name"]
            .as_str()
            .and_then(catalog_label)
            .map(str::to_owned);
        let is_fusion = fusion && id == "00-auto-fusion";
        p.tools = m["supports_tools"]
            .as_bool()
            .unwrap_or(is_fusion && any_tools);
        p.context = advertised_window(m);
        let name = if is_fusion {
            "fusion".to_string()
        } else {
            id.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' {
                        c
                    } else {
                        '-'
                    }
                })
                .take(48)
                .collect()
        };
        p.name = format!("exollmai-{name}");
        if p.validate().is_ok() && !result.iter().any(|other: &Provider| other.model == p.model) {
            result.push(p)
        }
    }
    if result.is_empty() {
        return Err(SdkError::new("No usable ExoLlmAI models discovered"));
    }
    Ok(result)
}

// Names derived from model IDs can collide after sanitization or when a
// local and a hosted instance offer the same model. Keep prior IDs stable.
fn assign_names(mut models: Vec<Provider>, saved: &[Provider]) -> Vec<Provider> {
    let mut taken: std::collections::HashSet<String> =
        saved.iter().map(|p| p.name.clone()).collect();
    for model in &mut models {
        if let Some(prior) = saved
            .iter()
            .find(|p| base_url(p).is_some() && p.same_target(model))
        {
            model.name.clone_from(&prior.name);
            continue;
        }
        let stem = model.name.clone();
        let mut index = 2;
        while !taken.insert(model.name.clone()) {
            model.name = format!("{stem}-{index}");
            index += 1;
        }
    }
    models
}

#[cfg(test)]
mod tests {
    #[test]
    fn models_with_matching_or_sanitized_ids_keep_distinct_destinations() {
        let profile: Provider = serde_json::from_value(json!({
            "name":"exollmai-auto", "protocol":"chat", "endpoint":format!("{LOCAL}{CHAT}"), "model":"auto"
        })).unwrap();
        let rows = json!({"data":[{"id":"test/chat"},{"id":"test-chat"},{"id":"test/chat"}]});
        let local = assign_names(catalog(&rows, profile.clone()).unwrap(), &[]);
        assert_eq!(local.len(), 2);
        assert_ne!(local[0].id(), local[1].id());
        let mut hosted = profile;
        hosted.endpoint = format!("https://example.invalid{CHAT}");
        let new = assign_names(catalog(&rows, hosted.clone()).unwrap(), &local);
        assert!(new.iter().all(|v| !local.iter().any(|p| p.id() == v.id())));
        let again = assign_names(catalog(&rows, hosted).unwrap(), &new);
        assert_eq!(new[0].id(), again[0].id());
        assert_eq!(new[1].id(), again[1].id());
    }

    use super::*;
    #[test]
    fn fusion_requires_advertisement() {
        let p = Provider {
            name: "exollmai".into(),
            display_name: None,
            endpoint: format!("{LOCAL}/v1/chat/completions"),
            model: "auto".into(),
            protocol: Protocol::Chat,
            key_env: None,
            session_auth: false,
            tools: false,
            context: None,
            effort: vec![],
        };
        let items=catalog(&json!({"data":[{"id":"00-auto-fusion","owned_by":"exollmai"},{"id":"auto"},{"id":"engine/one","supports_tools":true},{"id":"engine/two","supports_tools":false}]}),p.clone()).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].name, "exollmai-fusion");
        assert!(items[0].tools && !items[2].tools);
        let plain = catalog(&json!({"data":[{"id":"engine/two","name":"   Alpha Code  "}, {"id":"engine/other", "name":"bad\u{1b}label"}]}), p).unwrap();
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[0].label(), "Alpha Code");
        assert_eq!(plain[1].label(), "engine/other");
        assert_eq!(items[0].label(), "Fusion — Auto");
        assert!(!plain[0].tools);
        assert!(plain[0].effort.is_empty());
    }

    #[test]
    fn catalog_preserves_the_tightest_advertised_window_only_for_that_model() {
        let models = catalog(
            &json!({"data":[
                {"id":"00-auto-fusion","owned_by":"exollmai"},
                {"id":"local/large","contextWindow":262144},
                {"id":"local/small","context_window":32768,"max_context_window":262144},
                {"id":"local/missing","contextWindow":null,"context_window":0},
                {"id":"local/bad","context_window":-1,"context_length":"256k"}
            ]}),
            chat_profile("windows"),
        )
        .unwrap();
        assert_eq!(
            models.iter().map(|p| p.context).collect::<Vec<_>>(),
            [None, Some(262144), Some(32768), None, None]
        );
    }

    #[tokio::test]
    async fn window_lookup_encodes_the_model_and_verifies_the_provider() {
        let mut p = chat_profile("detail");
        p.endpoint = format!("https://detail.invalid/team{CHAT}");
        p.model = "groq/team/coder".into();
        p.session_auth = true;
        let auth = bearer("fixture-window").unwrap();
        remember(credential_scope(&p), auth.clone()).unwrap();
        let lookup = |status, data: Value| {
            move |request: reqwest::RequestBuilder| async move {
                let request = request.build().unwrap();
                assert_eq!(request.method(), reqwest::Method::GET);
                assert_eq!(
                    request.url().as_str(),
                    "https://detail.invalid/team/v1/models/team%2Fcoder"
                );
                assert_eq!(request.headers()[AUTHORIZATION], "Bearer fixture-window");
                assert!(request.headers()[AUTHORIZATION].is_sensitive());
                Ok(http::Response::builder()
                    .status(status)
                    .body(data.to_string())
                    .unwrap()
                    .into())
            }
        };
        let valid = json!({"model":{"modelId":"team/coder","platform":"groq","contextWindow":262144,"enabled":true}});
        assert_eq!(
            lookup_window(&p, lookup(200, valid.clone())).await,
            Some(262144)
        );
        for (field, value) in [
            ("modelId", json!("other")),
            ("platform", json!("other")),
            ("enabled", json!(false)),
            ("contextWindow", json!(null)),
            ("contextWindow", json!(0)),
        ] {
            let mut bad = valid.clone();
            bad["model"][field] = value;
            assert_eq!(lookup_window(&p, lookup(200, bad)).await, None);
        }
        for status in [401, 404, 500] {
            assert_eq!(lookup_window(&p, lookup(status, valid.clone())).await, None);
        }
        assert_eq!(session_header(&p).unwrap(), Some(auth.clone()));
        forget(&credential_scope(&p), &auth).unwrap();
        p.session_auth = false;
        for id in ["00-auto-fusion", "auto", "groq/..", "groq/", "no-platform"] {
            p.model = id.into();
            assert_eq!(
                lookup_window(&p, |_| async { panic!("Unexpected lookup") }).await,
                None
            );
        }
        p.model = "groq/team/coder".into();
        p.context = Some(32768);
        assert_eq!(
            lookup_window(&p, |_| async { panic!("Duplicate lookup") }).await,
            None
        );
    }

    #[tokio::test]
    async fn missing_and_invalid_credentials_are_local_errors() {
        assert!(matches!(
            discover_with_key(LOCAL, "  ".into()).await,
            Err(DiscoveryError::MissingCredential)
        ));
        let error = discover_with_key(LOCAL, "secret\ninjected".into())
            .await
            .unwrap_err();
        assert!(matches!(error, DiscoveryError::Other(_)));
        assert!(!error.to_string().contains("secret"));
        let name = format!("EXOFLOW_UNSET_TEST_KEY_{}", std::process::id());
        assert!(matches!(
            discover(LOCAL, Some(name)).await,
            Err(DiscoveryError::MissingCredential)
        ));
        assert!(matches!(
            discover_with_key("http://untrusted.invalid", "fixture".into()).await,
            Err(DiscoveryError::Other(_))
        ));
    }

    #[tokio::test]
    async fn login_is_bound_to_the_endpoint_and_revoked_on_401() {
        let base = "https://provider.invalid/team";
        // Run the real request builder, catalog parser and cache without a socket.
        let respond = |auth: Option<&'static str>, status: u16, body: &'static str| {
            move |request: reqwest::RequestBuilder| async move {
                let request = request.build().unwrap();
                assert_eq!(
                    request.url().as_str(),
                    "https://provider.invalid/team/v1/models"
                );
                let header = request.headers().get(AUTHORIZATION);
                assert_eq!(header.map(|v| v.to_str().unwrap()), auth);
                assert!(header.is_none_or(HeaderValue::is_sensitive));
                Ok(http::Response::builder()
                    .status(status)
                    .body(body)
                    .unwrap()
                    .into())
            }
        };
        let unauthorized = respond(None, 401, "private server error");
        assert!(matches!(
            fetch(base, None, None, unauthorized).await,
            Err(DiscoveryError::Unauthorized)
        ));
        let bad = respond(Some("Bearer wrong"), 401, "wrong");
        let rejected = fetch(base, None, Some(bearer("wrong").unwrap()), bad)
            .await
            .unwrap_err();
        assert!(matches!(rejected, DiscoveryError::Unauthorized));
        assert!(!rejected.to_string().contains("wrong"));
        let malformed = respond(Some("Bearer wrong"), 200, "{}");
        assert!(matches!(
            fetch(base, None, Some(bearer("wrong").unwrap()), malformed).await,
            Err(DiscoveryError::Other(_))
        ));
        assert!(stored(&format!("{base}{CHAT}")).unwrap().is_none());

        let catalog = r#"{"data":[{"id":"example","supports_tools":true}]}"#;
        let success = respond(Some("Bearer test-only"), 200, catalog);
        let options = fetch(
            &format!("{base}/v1/"),
            None,
            Some(bearer("test-only").unwrap()),
            success,
        )
        .await
        .unwrap();
        let saved = serde_json::to_string(&options[0]).unwrap();
        assert!(!saved.contains("test-only") && !format!("{options:?}").contains("test-only"));
        let p: Provider = serde_json::from_str(&saved).unwrap();
        assert_eq!(base_url(&p), Some(base));
        assert!(p.key_env.is_none() && p.session_auth && !needs_key(&p));
        let client = reqwest::Client::new();
        let request = p
            .inference_request(&client, &json!({}), session_header(&p).unwrap().as_ref())
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(request.url().as_str(), p.endpoint);
        assert_eq!(request.headers()[AUTHORIZATION], "Bearer test-only");
        assert!(request.headers()[AUTHORIZATION].is_sensitive());

        let mut other = p.clone();
        other.endpoint = format!("{base}/other{CHAT}");
        assert!(needs_key(&other) && session_header(&other).is_err());
        other.endpoint = format!("https://other.invalid{CHAT}");
        assert!(needs_key(&other) && session_header(&other).is_err());
        other.key_env = Some("EXOFLOW_OTHER".into());
        assert!(other.validate().is_err());
        other.session_auth = false;
        assert!(other.validate().is_ok() && session_header(&other).unwrap().is_none());

        forget(&p.endpoint, &bearer("old").unwrap()).unwrap();
        let refresh = respond(Some("Bearer test-only"), 200, catalog);
        assert!(fetch(base, None, None, refresh).await.unwrap()[0].session_auth);
        let revoked = respond(Some("Bearer test-only"), 401, "");
        assert!(matches!(
            fetch(base, None, None, revoked).await,
            Err(DiscoveryError::Unauthorized)
        ));
        assert!(needs_key(&p));
        assert!(session_header(&p).is_err());
    }

    fn chat_profile(host: &str) -> Provider {
        serde_json::from_value(json!({
            "name":"exollmai-chat","protocol":"chat","model":"sample",
            "endpoint":format!("https://{host}.invalid{CHAT}")
        }))
        .unwrap()
    }
    fn response(status: u16) -> std::future::Ready<reqwest::Result<reqwest::Response>> {
        std::future::ready(Ok(http::Response::builder()
            .status(status)
            .body("ignored")
            .unwrap()
            .into()))
    }

    #[tokio::test]
    async fn chat_retries_only_the_challenged_post_and_caches_only_a_successful_key() {
        let p = chat_profile("challenge");
        let client = reqwest::Client::new();
        let body = json!({"messages":[{"role":"user","content":"one turn"}]});
        let options = GatewayOptions {
            exollmai_login: Some(std::sync::Arc::new(|login| {
                assert_eq!(login.base, "https://challenge.invalid");
                login
                    .reply
                    .send(if login.rejected { "second" } else { "first" }.into())
                    .unwrap();
            })),
            ..Default::default()
        };
        let mut posts = 0;
        let result = send_chat(&p, &client, &body, &options, None, |req| {
            let req = req.build().unwrap();
            assert_eq!(req.url().as_str(), p.endpoint);
            assert_eq!(req.method(), reqwest::Method::POST);
            let actual: Value =
                serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
            assert_eq!(actual, body);
            assert!(stored(&p.endpoint).unwrap().is_none());
            let auth = req.headers().get(AUTHORIZATION);
            assert!(auth.is_none_or(HeaderValue::is_sensitive));
            let expected = [None, Some("Bearer first"), Some("Bearer second")];
            assert_eq!(auth.map(|v| v.to_str().unwrap()), expected[posts]);
            posts += 1;
            response(if posts == 3 { 200 } else { 401 })
        })
        .await
        .unwrap();
        assert_eq!(posts, 3);
        assert!(result.status().is_success());
        let result = send_chat(
            &p,
            &client,
            &body,
            &GatewayOptions::default(),
            None,
            |req| {
                assert_eq!(
                    req.build().unwrap().headers()[AUTHORIZATION],
                    "Bearer second"
                );
                response(401)
            },
        )
        .await;
        assert!(result.is_err());
        assert!(stored(&p.endpoint).unwrap().is_none());
    }

    #[tokio::test]
    async fn cancelled_login_or_non_auth_failure_never_resends_chat() {
        let p = chat_profile("cancel");
        let client = reqwest::Client::new();
        let mut posts = 0;
        let mut options = GatewayOptions::default();
        let cancel = options.signal.clone();
        options.exollmai_login = Some(std::sync::Arc::new(move |login| {
            cancel.cancel();
            let _ = login.reply.send("late-fixture".into());
        }));
        let result = send_chat(&p, &client, &Value::Null, &options, None, |_| {
            posts += 1;
            response(401)
        })
        .await;
        assert!(result.is_err());
        assert_eq!(posts, 1);
        assert!(stored(&p.endpoint).unwrap().is_none());
        let opts = GatewayOptions {
            exollmai_login: Some(std::sync::Arc::new(|_| panic!("Unexpected prompt"))),
            ..Default::default()
        };
        for code in [403, 429, 503] {
            let result = send_chat(&p, &client, &Value::Null, &opts, None, |_| {
                posts += 1;
                response(code)
            })
            .await
            .unwrap();
            assert_eq!(result.status().as_u16(), code);
        }
        assert_eq!(posts, 4);
    }

    #[tokio::test]
    async fn missing_environment_key_pauses_before_post_and_respects_attempt_limit() {
        let mut p = chat_profile("missing");
        p.key_env = Some(format!("EXOFLOW_TEST_UNSET_{}", std::process::id()));
        assert!(needs_key(&p));
        let client = reqwest::Client::new();
        let options = GatewayOptions {
            exollmai_login: Some(std::sync::Arc::new(|login| {
                login.reply.send("test-only".into()).unwrap()
            })),
            ..Default::default()
        };
        let mut posts = 0;
        let result = send_chat(&p, &client, &Value::Null, &options, None, |req| {
            posts += 1;
            assert_eq!(
                req.build().unwrap().headers()[AUTHORIZATION],
                "Bearer test-only"
            );
            response(401)
        })
        .await;
        assert!(result.unwrap_err().to_string().contains("three"));
        assert_eq!(posts, 3);
        assert!(needs_key(&p));
        send_chat(&p, &client, &Value::Null, &options, None, |_| response(200))
            .await
            .unwrap();
        assert!(!needs_key(&p));
        let mut other = p.clone();
        other.key_env = Some(format!("EXOFLOW_OTHER_UNSET_{}", std::process::id()));
        assert!(needs_key(&other));
        assert!(session_header(&other).unwrap().is_none());
        forget(&credential_scope(&p), &bearer("test-only").unwrap()).unwrap();
    }

    #[tokio::test]
    async fn a_late_discovery_success_does_not_commit_a_cancelled_login() {
        let p = chat_profile("late");
        let pending = PendingLogin::default();
        let models = fetch_with(
            base_url(&p).unwrap(),
            None,
            Some(bearer("test-only").unwrap()),
            |_| async {
                Ok(http::Response::builder()
                    .status(200)
                    .body(r#"{"data":[{"id":"sample"}]}"#)
                    .unwrap()
                    .into())
            },
            |scope, key| {
                pending.0.set((scope, key)).unwrap();
                Ok(())
            },
        )
        .await
        .unwrap();
        assert!(needs_key(&models[0]));
        drop(pending);
        assert!(stored(&p.endpoint).unwrap().is_none());
    }

    // The reader is a new process. It cannot use an in-memory key from the writer.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn credentials_and_urls_survive_process_restart() {
        const CHILD: &str = "EXOFLOW_PROFILE_CHILD";
        let Some(phase) = std::env::var_os(CHILD) else {
            let root =
                std::env::temp_dir().join(format!("exoflow-roundtrip-{}", std::process::id()));
            std::fs::create_dir(&root).unwrap();
            for phase in ["write", "read"] {
                let result = std::process::Command::new(std::env::current_exe().unwrap())
                    .arg("--exact")
                    .arg("providers::exollmai::tests::credentials_and_urls_survive_process_restart")
                    .current_dir(&root)
                    .env_clear()
                    .env("HOME", &root)
                    .env(CHILD, phase)
                    .output()
                    .unwrap();
                assert!(
                    result.status.success()
                        && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                    "child {phase} failed: {}",
                    String::from_utf8_lossy(&result.stdout)
                );
                if phase == "write" {
                    for file in [
                        "exFlow/credentials.json",
                        "exFlow/providers.json",
                        "exFlow/exollmai-servers.json",
                        "exoflow/credentials.key",
                    ] {
                        let bytes = std::fs::read(root.join("exocore").join(file)).unwrap();
                        assert!(!bytes.windows(12).any(|s| s == b"mock-private"));
                    }
                }
            }
            assert!(!root.join("exocore/exFlow/credentials.json").exists());
            assert!(!root.join("exocore/exoflow/credentials.key").exists());
            std::fs::remove_dir_all(root).unwrap();
            return;
        };
        let root = std::env::current_dir().unwrap();
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("exoflow-roundtrip-")
        );
        assert_eq!(crate::config::provider_dir(), root.join("exocore/exFlow"));
        assert_eq!(crate::config::config_dir(), root.join("exocore/exoflow"));
        vault::DISPOSABLE_PROFILE.set(true);
        let base = "https://example.invalid/team";
        let client = reqwest::Client::new();
        let options = GatewayOptions::default();
        if phase == "write" {
            let pending = PendingLogin::default();
            let models = fetch_with(
                base,
                None,
                Some(bearer("mock-private-exo").unwrap()),
                |req| async move {
                    assert_eq!(
                        req.build().unwrap().headers()[AUTHORIZATION],
                        "Bearer mock-private-exo"
                    );
                    Ok(http::Response::builder()
                        .status(200)
                        .body(r#"{"data":[{"id":"other"},{"id":"team/dev","name":"Code Studio","supports_tools":true}]}"#)
                        .unwrap()
                        .into())
                },
                |scope, key| {
                    pending.0.set((scope, key)).unwrap();
                    Ok(())
                },
            )
            .await
            .unwrap();
            pending.accept(&models).unwrap();
            save_discovered(models[1].clone()).unwrap();
        } else {
            assert_eq!(saved_urls().unwrap(), [base]);

            fetch(base, None, None, |req| async move {
                assert_eq!(
                    req.build().unwrap().headers()[AUTHORIZATION],
                    "Bearer mock-private-exo"
                );
                Ok(http::Response::builder()
                    .status(200)
                    .body(r#"{"data":[{"id":"other"},{"id":"team/dev","name":"Code Studio","supports_tools":true}]}"#)
                    .unwrap()
                    .into())
            })
            .await
            .unwrap();
        }
        // Build the first real POST from the stored selection in both the
        // selecting process and the restored one. No validation chat is needed.
        assert!(find("custom/exollmai-other").is_none());
        let selected = find("custom/exollmai-team-dev").unwrap();
        assert!(!needs_key(&selected));
        assert_eq!(selected.label(), "Code Studio");
        let tools =
            [json!({"type":"function","function":{"name":"read","parameters":{"type":"object"}}})];
        let body = selected
            .request(
                vec![json!({"role":"user","content":"Read the project"})],
                "System",
                &tools,
                1200,
            )
            .unwrap();
        let mut posts = 0;
        let result = send_chat(&selected, &client, &body, &options, None, |req| {
            posts += 1;
            let request = req.build().unwrap();
            assert_eq!(request.method(), "POST");
            assert_eq!(request.url().as_str(), "https://example.invalid/team/v1/chat/completions");
            assert_eq!(request.headers()[AUTHORIZATION], "Bearer mock-private-exo");
            let sent: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
            assert_eq!(sent["model"],"team/dev");
            assert_eq!(sent["stream"],true);
            assert_eq!(sent["tools"],json!(tools));
            assert_eq!(sent["messages"],json!([
                {"role":"system","content":"System"},{"role":"user","content":"Read the project"}
            ]));
            response(200)
        }).await.unwrap();
        assert!(result.status().is_success());
        assert_eq!(posts, 1);
        for (name, protocol) in [
            ("chat", Protocol::Chat),
            ("messages", Protocol::Anthropic),
            ("responses", Protocol::Responses),
            ("exo", Protocol::Exocore),
        ] {
            let mut p = chat_profile("custom");
            p.name = name.into();
            p.protocol = protocol;
            let key = format!("mock-private-{name}");
            let confirmed = std::sync::Arc::new(std::sync::OnceLock::new());
            let validation = if phase == "write" {
                Some(Validation {
                    initial: Some(key_header(&p, &key).unwrap()),
                    confirmed: confirmed.clone(),
                })
            } else {
                p = find(&p.id()).unwrap();
                assert!(p.session_auth);
                None
            };
            let resp = send_chat(&p, &client, &json!({}), &options, validation, |req| {
                let req = req.build().unwrap();
                assert_eq!(
                    req.url().as_str(),
                    "https://custom.invalid/v1/chat/completions"
                );
                if protocol == Protocol::Anthropic {
                    assert!(!req.headers().contains_key(AUTHORIZATION));
                    assert_eq!(req.headers()["x-api-key"], key);
                } else {
                    assert_eq!(req.headers()[AUTHORIZATION], format!("Bearer {key}"));
                }
                response(200)
            })
            .await
            .unwrap();
            assert!(resp.status().is_success());
            if phase == "write" {
                assert!(stored(&credential_scope(&p)).unwrap().is_none());
                save_registration(p.clone(), &options.signal, confirmed.get()).unwrap();
            }
            p.endpoint.push_str("/different");
            assert!(stored(&credential_scope(&p)).unwrap().is_none());
        }
        if phase == "read" {
            clear_saved().unwrap();
            assert!(installed().is_empty() && saved_urls().unwrap().is_empty());
        }
    }
}
