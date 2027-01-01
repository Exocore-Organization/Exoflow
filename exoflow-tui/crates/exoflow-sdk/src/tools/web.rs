use std::{
    net::IpAddr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Client, Url, redirect};
use serde_json::Value;
use tokio::time::timeout;

use super::base::ToolContext;
use crate::error::{Result, SdkError};

const MAX_WEB_BYTES: usize = 2 * 1024 * 1024;
const MAX_WEB_INPUT_CHARS: usize = 8192;
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
struct SearchResult {
    title: String,
    url: String,
    snippet: String,
}

#[derive(Clone, Copy)]
enum Provider {
    BingNews,
    Brave,
    Bing,
    DuckDuckGo,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::BingNews => "Bing News",
            Self::Brave => "Brave",
            Self::Bing => "Bing",
            Self::DuckDuckGo => "DuckDuckGo",
        }
    }
    fn url(self, query: &str) -> String {
        let query = percent_encode(query);
        match self {
            Self::BingNews => {
                format!("https://www.bing.com/news/search?q={query}&setlang=en-US&cc=US")
            }
            Self::Brave => format!("https://search.brave.com/search?q={query}"),
            Self::Bing => format!("https://www.bing.com/search?q={query}"),
            Self::DuckDuckGo => format!("https://html.duckduckgo.com/html/?q={query}"),
        }
    }
    fn parse(self, html: &str) -> Vec<SearchResult> {
        match self {
            Self::BingNews => parse_bing_news(html),
            Self::Brave => parse_brave(html),
            Self::Bing => parse_bing(html),
            Self::DuckDuckGo => parse_duckduckgo(html),
        }
    }
}

pub(super) async fn fetch_site(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let target = input
        .get("url")
        .map(|value| match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    if target.is_empty() {
        return Ok("Error: URL is required".into());
    }
    if target.chars().count() > MAX_WEB_INPUT_CHARS {
        return Ok("Error: URL exceeds the 8192-character limit".into());
    }
    if let Err(error) = validate_url(&target) {
        return Ok(format!("Error: {error}"));
    }
    let cancellation = context
        .map(|ctx| ctx.cancellation.clone())
        .unwrap_or_default();
    let jina_url = format!("https://r.jina.ai/{target}");
    let result = timeout(Duration::from_secs(20), async {
        match request_text(
            &jina_url,
            "Exocode/1.0",
            Duration::from_secs(20),
            &cancellation,
            MAX_WEB_BYTES,
        )
        .await
        {
            Ok((body, status)) if status.is_success() => Ok((body, status.as_u16())),
            _ => {
                let (body, status) = request_text(
                    &target,
                    "Exocode/1.0",
                    Duration::from_secs(20),
                    &cancellation,
                    MAX_WEB_BYTES,
                )
                .await?;
                if !status.is_success() {
                    return Err(SdkError::new(format!(
                        "Failed to fetch site directly ({} {})",
                        status.as_u16(),
                        status.canonical_reason().unwrap_or("")
                    )));
                }
                let is_html = body.to_ascii_lowercase().contains("<html")
                    || body.to_ascii_lowercase().contains("<!doctype html");
                Ok((
                    if is_html { html_to_text(&body) } else { body },
                    status.as_u16(),
                ))
            }
        }
    })
    .await;
    match result {
        Err(_) => Ok("Error: Fetch timed out after 20 seconds".into()),
        Ok(Err(error)) => Ok(format!("Error: {error}")),
        Ok(Ok((body, status))) => {
            let output: String = body.chars().take(30_000).collect();
            let content = if output.is_empty() {
                "No content found on the page."
            } else {
                &output
            };
            let body = format!(
                "==> fetching site content\n==> response received, converting to Markdown\n\n{content}"
            );
            Ok(super::tool_text(
                &format!("Fetch: {target}"),
                &format!("url: {target} | HTTP {status} | {} bytes", output.len()),
                &body,
            ))
        }
    }
}

pub(super) async fn search(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let query = input
        .get("query")
        .map(|value| match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    if query.is_empty() {
        return Ok("Error: Query is required".into());
    }
    if query.chars().count() > MAX_WEB_INPUT_CHARS {
        return Ok("Error: Query exceeds the 8192-character limit".into());
    }
    let news = regex::Regex::new(r"(?i)\b(?:news|headlines?|breaking)\b")
        .unwrap()
        .is_match(&query);
    let broad_world = regex::Regex::new(r"(?i)\b(?:world|global|international)\b")
        .unwrap()
        .is_match(&query)
        && !regex::Regex::new(
            r"(?i)\b(?:ai|technology|tech|science|business|sports|health|climate)\b",
        )
        .unwrap()
        .is_match(&query);
    let search_query = if broad_world {
        format!("{query} site:apnews.com/article")
    } else {
        query.clone()
    };
    let cancellation = context
        .map(|ctx| ctx.cancellation.clone())
        .unwrap_or_default();
    let providers: Vec<Provider> = if news {
        vec![
            Provider::BingNews,
            Provider::Brave,
            Provider::Bing,
            Provider::DuckDuckGo,
        ]
    } else {
        vec![Provider::Brave, Provider::Bing, Provider::DuckDuckGo]
    };

    let mut failures = Vec::new();
    let mut parsed = Vec::new();
    if news {
        let futures = providers
            .iter()
            .map(|provider| fetch_search_provider(*provider, &search_query, cancellation.clone()));
        for (provider, result) in providers
            .iter()
            .zip(futures_util::future::join_all(futures).await)
        {
            match result {
                Ok(results) if results.is_empty() => {
                    failures.push(format!("{} returned no parseable results", provider.name()))
                }
                Ok(results) => parsed.extend(results),
                Err(error) => failures.push(error.to_string()),
            }
        }
        let ranked = rank_news(parsed, &query);
        if ranked.is_empty() {
            return Ok(format!(
                "Error: Web search found no relevant current news results. {}",
                failures.join("; ")
            ));
        }
        return Ok(format_results(&query, ranked, 12));
    }

    for provider in providers {
        match fetch_search_provider(provider, &search_query, cancellation.clone()).await {
            Ok(results) if !results.is_empty() => {
                return Ok(format_results(&query, dedupe(results), 10));
            }
            Ok(_) => failures.push(format!("{} returned no parseable results", provider.name())),
            Err(error) => failures.push(error),
        }
    }
    let _ = parsed;
    Ok(format!("Error: Web search failed. {}", failures.join("; ")))
}

async fn fetch_search_provider(
    provider: Provider,
    query: &str,
    cancellation: tokio_util::sync::CancellationToken,
) -> std::result::Result<Vec<SearchResult>, String> {
    let url = provider.url(query);
    let result = timeout(Duration::from_secs(10), async {
        let (body, status) = request_text_with_headers(
            &url,
            USER_AGENT,
            Duration::from_secs(10),
            &cancellation,
            MAX_WEB_BYTES,
            true,
        )
        .await
        .map_err(|error| error.to_string())?;
        if !status.is_success() {
            return Err(format!("{} returned {}", provider.name(), status.as_u16()));
        }
        Ok(provider.parse(&body))
    })
    .await;
    match result {
        Err(_) => Err(format!("{} timed out", provider.name())),
        Ok(Err(error)) => Err(format!("{}: {error}", provider.name())),
        Ok(Ok(items)) => Ok(items),
    }
}

async fn request_text(
    url: &str,
    user_agent: &str,
    duration: Duration,
    cancel: &tokio_util::sync::CancellationToken,
    cap: usize,
) -> Result<(String, reqwest::StatusCode)> {
    request_text_with_headers(url, user_agent, duration, cancel, cap, false).await
}

async fn request_text_with_headers(
    url: &str,
    user_agent: &str,
    duration: Duration,
    cancel: &tokio_util::sync::CancellationToken,
    cap: usize,
    search_headers: bool,
) -> Result<(String, reqwest::StatusCode)> {
    validate_url(url)?;
    let client = Client::builder()
        .timeout(duration)
        .redirect(redirect::Policy::custom(|attempt| {
            if url_is_allowed(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(SdkError::from)?;
    let mut request = client
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent);
    if search_headers {
        request = request
            .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml")
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.9");
    }
    let response = tokio::select! {
        _ = cancel.cancelled() => return Err(SdkError::new("request cancelled")),
        response = request.send() => response.map_err(SdkError::from)?,
    };
    let status = response.status();
    if let Some(length) = response.content_length()
        && length > cap as u64
    {
        return Err(SdkError::new(format!(
            "web response exceeded the {cap}-byte limit"
        )));
    }
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    use futures_util::StreamExt;
    while let Some(chunk) = tokio::select! {
        _ = cancel.cancelled() => return Err(SdkError::new("request cancelled")),
        chunk = stream.next() => chunk,
    } {
        let chunk = chunk.map_err(SdkError::from)?;
        if bytes.len().saturating_add(chunk.len()) > cap {
            return Err(SdkError::new(format!(
                "web response exceeded the {cap}-byte limit"
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), status))
}

fn validate_url(value: &str) -> Result<()> {
    let url = Url::parse(value).map_err(|error| SdkError::new(format!("invalid URL: {error}")))?;
    if url_is_allowed(&url) {
        Ok(())
    } else {
        Err(SdkError::new("only public HTTP and HTTPS URLs are allowed"))
    }
}

fn url_is_allowed(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost")
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(ip) => {
                !ip.is_private()
                    && !ip.is_loopback()
                    && !ip.is_link_local()
                    && !ip.is_unspecified()
                    && !ip.is_broadcast()
            }
            IpAddr::V6(ip) => {
                !ip.is_loopback()
                    && !ip.is_unspecified()
                    && !(ip.segments()[0] & 0xfe00 == 0xfc00)
                    && !(ip.segments()[0] & 0xffc0 == 0xfe80)
            }
        };
    }
    true
}

fn format_results(query: &str, results: Vec<SearchResult>, limit: usize) -> String {
    let results = dedupe(results).into_iter().take(limit).collect::<Vec<_>>();
    let total = results.len();
    let mut output = Vec::new();
    for (index, item) in results.into_iter().enumerate() {
        output.push(format!("[{}] {}\n    {}", index + 1, item.title, item.url));
        if !item.snippet.is_empty() {
            output.push(format!("    {}", item.snippet));
        }
    }
    super::tool_text(
        &format!("Search: \"{query}\""),
        &format!("query: \"{query}\" | {total} results"),
        &output.join("\n"),
    )
}

fn dedupe(items: Vec<SearchResult>) -> Vec<SearchResult> {
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.url.clone()))
        .collect()
}

fn parse_bing(html: &str) -> Vec<SearchResult> {
    let mut output = Vec::new();
    for block in tag_blocks(html, "li") {
        let open = block.split('>').next().unwrap_or("");
        if !attribute(open, "class")
            .is_some_and(|value| value.split_whitespace().any(|part| part == "b_algo"))
        {
            continue;
        }
        let Some((title, href)) = first_anchor(block) else {
            continue;
        };
        let snippet = first_tag_text(block, "p").unwrap_or_default();
        if let Some(url) = normalize_search_url(&href) {
            output.push(SearchResult {
                title,
                url,
                snippet,
            });
        }
        if output.len() == 10 {
            break;
        }
    }
    output
}

fn parse_bing_news(html: &str) -> Vec<SearchResult> {
    let mut output = Vec::new();
    for block in tag_blocks(html, "div") {
        let open = block.split('>').next().unwrap_or("");
        let classes = attribute(open, "class").unwrap_or_default();
        if !classes.split_whitespace().any(|part| part == "news-card")
            || !classes.split_whitespace().any(|part| part == "newsitem")
        {
            continue;
        }
        let anchor = find_anchor_class(block, "title");
        let title = attribute(open, "data-title")
            .or_else(|| anchor.as_ref().map(|item| item.0.clone()))
            .unwrap_or_default();
        let url = attribute(open, "url")
            .or_else(|| anchor.as_ref().map(|item| item.1.clone()))
            .unwrap_or_default();
        let lower = title.to_ascii_lowercase();
        if title.is_empty()
            || [
                "quiz",
                "crossword",
                "dictionary",
                "word of the day",
                "worksheet",
            ]
            .iter()
            .any(|word| lower.contains(word))
        {
            continue;
        }
        let author = find_div_class_text(block, "source")
            .unwrap_or_default()
            .replace("on MSN", "");
        let date = attribute(block, "aria-label").unwrap_or_default();
        let snippet = find_div_class_text(block, "snippet").unwrap_or_default();
        let details = [author.trim(), date.trim(), snippet.trim()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" | ");
        if let Some(url) = normalize_search_url(&url) {
            output.push(SearchResult {
                title,
                url,
                snippet: details,
            });
        }
        if output.len() == 10 {
            break;
        }
    }
    output
}

fn parse_brave(html: &str) -> Vec<SearchResult> {
    let mut output = Vec::new();
    for block in tag_blocks(html, "div") {
        let open = block.split('>').next().unwrap_or("");
        if attribute(open, "data-type").as_deref() != Some("web")
            || !attribute(open, "class").is_some_and(|classes| classes.contains("snippet"))
        {
            continue;
        }
        let Some((_, url)) = first_anchor(block) else {
            continue;
        };
        let title = find_div_class_text(block, "search-snippet-title")
            .or_else(|| find_anchor_class(block, "search-snippet-title").map(|item| item.0))
            .unwrap_or_default();
        let snippet = find_div_class_text(block, "content").unwrap_or_default();
        if let Some(url) = normalize_search_url(&url) {
            output.push(SearchResult {
                title,
                url,
                snippet,
            });
        }
        if output.len() == 10 {
            break;
        }
    }
    output
}

fn parse_duckduckgo(html: &str) -> Vec<SearchResult> {
    let pattern =
        regex::Regex::new(r#"(?is)<a\b[^>]*class=["'][^"']*result__a[^"']*["'][^>]*>(.*?)</a>"#)
            .unwrap();
    let snippet_pattern = regex::Regex::new(
        r#"(?is)<a\b[^>]*class=["'][^"']*result__snippet[^"']*["'][^>]*>(.*?)</a>"#,
    )
    .unwrap();
    let mut output = Vec::new();
    for capture in pattern.captures_iter(html) {
        let start = capture.get(0).unwrap().end();
        let tail = &html[start..html.len().min(start + 3000)];
        let Some(snippet) = snippet_pattern.captures(tail) else {
            continue;
        };
        let full = capture.get(0).unwrap().as_str();
        let open = full.split('>').next().unwrap_or("");
        let Some(href) = attribute(open, "href") else {
            continue;
        };
        if let Some(url) = normalize_search_url(&href) {
            output.push(SearchResult {
                title: html_to_text(&capture[1]),
                url,
                snippet: html_to_text(&snippet[1]),
            });
        }
        if output.len() == 10 {
            break;
        }
    }
    output
}

fn tag_blocks<'a>(html: &'a str, tag: &str) -> Vec<&'a str> {
    let pattern = regex::Regex::new(&format!(r"(?is)<{tag}\b[^>]*>|</{tag}\s*>")).unwrap();
    let mut blocks = Vec::new();
    let mut open: Option<usize> = None;
    let mut depth = 0usize;
    for item in pattern.find_iter(html) {
        if item.as_str().starts_with("</") {
            depth = depth.saturating_sub(1);
            if depth == 0
                && let Some(start) = open.take()
            {
                blocks.push(&html[start..item.end()]);
            }
        } else if item.as_str().ends_with("/>") {
            continue;
        } else if depth == 0 {
            open = Some(item.start());
            depth = 1;
        } else {
            depth += 1;
        }
    }
    blocks
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let name = regex::escape(name);
    let pattern = regex::Regex::new(&format!(
        r#"(?is)\b{name}\s*=\s*"([^"]*)"|\b{name}\s*=\s*'([^']*)'"#
    ))
    .ok()?;
    let capture = pattern.captures(tag)?;
    capture
        .get(1)
        .or_else(|| capture.get(2))
        .map(|value| decode_entities(value.as_str()))
}

fn first_anchor(block: &str) -> Option<(String, String)> {
    let pattern = regex::Regex::new(r"(?is)<a\b([^>]*)>(.*?)</a>").ok()?;
    pattern
        .captures(block)
        .and_then(|capture| Some((html_to_text(&capture[2]), attribute(&capture[1], "href")?)))
}

fn find_anchor_class(block: &str, class: &str) -> Option<(String, String)> {
    let pattern = regex::Regex::new(r"(?is)<a\b([^>]*)>(.*?)</a>").ok()?;
    pattern.captures_iter(block).find_map(|capture| {
        let classes = attribute(&capture[1], "class")?;
        classes
            .split_whitespace()
            .any(|value| value.contains(class))
            .then(|| (html_to_text(&capture[2]), attribute(&capture[1], "href")))
            .and_then(|(title, href)| Some((title, href?)))
    })
}

fn first_tag_text(block: &str, tag: &str) -> Option<String> {
    let pattern = regex::Regex::new(&format!(r"(?is)<{tag}\b[^>]*>(.*?)</{tag}>")).ok()?;
    pattern
        .captures(block)
        .map(|capture| html_to_text(&capture[1]))
}

fn find_div_class_text(block: &str, class: &str) -> Option<String> {
    tag_blocks(block, "div").into_iter().find_map(|div| {
        let open = div.split('>').next()?;
        let classes = attribute(open, "class")?;
        classes
            .split_whitespace()
            .any(|value| value.contains(class))
            .then(|| html_to_text(div))
    })
}

fn normalize_search_url(raw: &str) -> Option<String> {
    let raw = decode_entities(raw);
    let base = Url::parse("https://www.bing.com").ok()?;
    let url = Url::parse(&raw).or_else(|_| base.join(&raw)).ok()?;
    let query = url.query_pairs().collect::<Vec<_>>();
    if let Some((_, value)) = query.iter().find(|(key, _)| key == "uddg") {
        return Some(value.to_string());
    }
    if let Some((_, value)) = query.iter().find(|(key, _)| key == "u")
        && let Some(encoded) = value.strip_prefix("a1")
        && let Ok(bytes) = STANDARD.decode(encoded)
    {
        let target = String::from_utf8_lossy(&bytes).into_owned();
        if target.starts_with("http://") || target.starts_with("https://") {
            return Some(target);
        }
    }
    Some(url.to_string())
}

fn html_to_text(input: &str) -> String {
    let scripts = regex::Regex::new(r"(?is)<script\b.*?</script\s*>|<style\b.*?</style\s*>")
        .unwrap()
        .replace_all(input, " ");
    let breaks = regex::Regex::new(r"(?is)<br\s*/?>")
        .unwrap()
        .replace_all(&scripts, " ");
    let tags = regex::Regex::new(r"(?s)<[^>]+>")
        .unwrap()
        .replace_all(&breaks, " ");
    decode_entities(&tags)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn decode_entities(input: &str) -> String {
    let mut value = input.to_owned();
    for (entity, replacement) in [
        ("&amp;", "&"),
        ("&apos;", "'"),
        ("&#39;", "'"),
        ("&gt;", ">"),
        ("&lt;", "<"),
        ("&nbsp;", " "),
        ("&quot;", "\""),
    ] {
        value = value.replace(entity, replacement);
    }
    let numeric = regex::Regex::new(r"&#(x[0-9a-fA-F]+|[0-9]+);").unwrap();
    numeric
        .replace_all(&value, |caps: &regex::Captures<'_>| {
            let raw = &caps[1];
            let parsed = if let Some(hex) = raw.strip_prefix('x') {
                u32::from_str_radix(hex, 16).ok()
            } else {
                raw.parse::<u32>().ok()
            };
            parsed
                .and_then(char::from_u32)
                .unwrap_or('\u{fffd}')
                .to_string()
        })
        .into_owned()
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn rank_news(results: Vec<SearchResult>, query: &str) -> Vec<SearchResult> {
    let query_terms = query_terms(query);
    let mut scored = dedupe(results)
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            if !is_current_news(&item.snippet)
                || is_generic_news(&item)
                || is_irrelevant_news(&item, query)
            {
                return None;
            }
            let title = item.title.to_ascii_lowercase();
            let snippet = item.snippet.to_ascii_lowercase();
            let score = query_terms
                .iter()
                .map(|term| {
                    if title.contains(term) {
                        3
                    } else if snippet.contains(term) {
                        1
                    } else {
                        0
                    }
                })
                .sum::<i32>();
            Some((index, score, item))
        })
        .collect::<Vec<_>>();
    scored.sort_by_key(|(index, score, _)| (-score, *index));
    scored
        .into_iter()
        .map(|(_, _, item)| item)
        .take(12)
        .collect()
}

fn query_terms(query: &str) -> Vec<String> {
    let common = [
        "news",
        "headline",
        "headlines",
        "breaking",
        "latest",
        "today",
        "current",
        "world",
        "global",
        "international",
        "the",
        "and",
        "for",
        "with",
        "from",
        "about",
    ];
    regex::Regex::new(r"[a-z0-9]+")
        .unwrap()
        .find_iter(&query.to_ascii_lowercase())
        .map(|m| m.as_str().to_owned())
        .filter(|term| {
            term.len() > 3
                && !common.contains(&term.as_str())
                && !regex::Regex::new(r"^20\d\d$").unwrap().is_match(term)
        })
        .collect()
}

fn is_current_news(snippet: &str) -> bool {
    let text = snippet.to_ascii_lowercase();
    if ["today", "yesterday", "just now"]
        .iter()
        .any(|word| text.contains(word))
    {
        return true;
    }
    if let Some(capture) =
        regex::Regex::new(r"(?i)\b(\d+)\s*(minutes?|mins?|hours?|hrs?|days?)\s+ago\b")
            .unwrap()
            .captures(&text)
    {
        let count = capture[1].parse::<u32>().unwrap_or(u32::MAX);
        let unit = capture[2].to_ascii_lowercase();
        return if unit.starts_with('m') {
            count <= 72 * 60
        } else if unit.starts_with('h') {
            count <= 72
        } else {
            count <= 3
        };
    }
    if let Some(capture) = regex::Regex::new(r"(?i)\b(\d+)\s*(?:hours?|days?)\b")
        .unwrap()
        .captures(&text)
    {
        let count = capture[1].parse::<u32>().unwrap_or(u32::MAX);
        return if capture[0].to_ascii_lowercase().contains("hour") {
            count <= 72
        } else {
            count <= 3
        };
    }
    if let Some(capture) = regex::Regex::new(r"\b(20\d{2})[-/](\d{1,2})[-/](\d{1,2})\b")
        .unwrap()
        .captures(&text)
    {
        let (Ok(y), Ok(m), Ok(d)) = (
            capture[1].parse::<i64>(),
            capture[2].parse::<u32>(),
            capture[3].parse::<u32>(),
        ) else {
            return false;
        };
        let age = current_day_number() - days_from_civil(y, m, d);
        return (-1..=3).contains(&age);
    }
    // The source treats missing or unparseable dates as current.
    true
}

fn is_generic_news(item: &SearchResult) -> bool {
    let url = Url::parse(&item.url).ok();
    let path = url
        .as_ref()
        .map(|url| url.path().trim_matches('/'))
        .unwrap_or("");
    let generic = [
        "business",
        "live",
        "markets",
        "news",
        "us",
        "world",
        "world-news",
        "china",
    ];
    let segments = path
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let generic_path =
        segments.len() <= 2 && segments.iter().all(|segment| generic.contains(segment));
    let title = item.title.to_ascii_lowercase();
    path.is_empty()
        || generic_path
        || [
            "latest top stories",
            "news archive",
            "headlines and analysis",
        ]
        .iter()
        .any(|term| title.contains(term))
}

fn is_irrelevant_news(item: &SearchResult, query: &str) -> bool {
    let title = item.title.to_ascii_lowercase();
    let snippet = item.snippet.to_ascii_lowercase();
    let query = query.to_ascii_lowercase();
    let education_query = ["education", "school", "student", "classroom", "assembly"]
        .iter()
        .any(|term| query.contains(term));
    let noise = [
        "school assembly",
        "student assembly",
        "quiz",
        "crossword",
        "worksheet",
        "word of the day",
    ];
    if !education_query
        && noise
            .iter()
            .any(|term| title.contains(term) || snippet.contains(term))
    {
        return true;
    }
    let section = [
        "news bulletin",
        "news roundup",
        "news archive",
        "global brief",
        "headlines for",
    ]
    .iter()
    .any(|term| title.contains(term));
    if section {
        return true;
    }
    let tech_query = [
        "ai",
        "technology",
        "tech",
        "science",
        "business",
        "sports",
        "health",
        "climate",
    ]
    .iter()
    .any(|term| query.contains(term));
    if !tech_query
        && ["ai news", "technology news", "tech news"]
            .iter()
            .any(|term| title.contains(term))
    {
        return true;
    }
    if ["opinion", "editorial", "commentary"]
        .iter()
        .any(|term| snippet.contains(term))
    {
        return true;
    }
    if ["wikipedia", "collegeboard", "audemarspiguet"]
        .iter()
        .any(|host| item.url.to_ascii_lowercase().contains(host))
    {
        return true;
    }
    false
}

fn current_day_number() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
        / 86_400
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy =
        (153 * (i64::from(month) + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
