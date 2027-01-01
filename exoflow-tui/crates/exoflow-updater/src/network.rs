//! GitHub release discovery and downloads. Accept only the canonical repository
//! or GitHub's HTTPS release-asset CDN, including each redirect.
use crate::{Result, atomic, manifest::*, read_bounded, require};
use reqwest::{Client, Response, StatusCode, header, redirect};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};

const MAX_METADATA: u64 = 2 * 1024 * 1024;
pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("ExoFlow/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .redirect(redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() < 4
                && url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && matches!(
                    url.host_str(),
                    Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(1800))
        .build()?)
}

#[derive(Deserialize)]
pub(crate) struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
}
impl Release {
    pub(crate) fn notes(&self) -> String {
        self.body
            .as_deref()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(4096)
            .collect()
    }
    fn contains(&self, url: &str, size: u64) -> bool {
        self.assets
            .iter()
            .any(|a| a.browser_download_url == url && a.size == size)
    }
    pub(crate) fn check_assets(&self, manifest: &Manifest) -> Result<()> {
        let full = &manifest.package;
        require(
            self.contains(&full.url, full.size),
            "Signed package missing or size differs on GitHub",
        )?;
        for d in &manifest.deltas {
            require(
                self.contains(&d.patch.url, d.patch.size),
                "Signed delta missing or size differs on GitHub",
            )?;
        }
        Ok(())
    }
}
pub(crate) fn newest(data: &[u8], beta: bool) -> Result<Option<(Version, Release)>> {
    let all: Vec<Release> = serde_json::from_slice(data)?;
    Ok(all
        .into_iter()
        .filter_map(|release| {
            let v = version(release.tag_name.strip_prefix('v')?).ok()?;
            if release.draft || (!beta && (release.prerelease || !v.pre.is_empty())) {
                return None;
            }
            Some((v, release))
        })
        .max_by(|a, b| a.0.cmp(&b.0)))
}

pub(crate) async fn body(mut response: Response, limit: u64) -> Result<Vec<u8>> {
    require(
        response.status() == StatusCode::OK,
        format!(
            "GitHub metadata request returned HTTP {}",
            response.status()
        ),
    )?;
    let mut result = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        require(
            (result.len() + chunk.len()) as u64 <= limit,
            "Oversized metadata",
        )?;
        result.extend_from_slice(&chunk);
    }
    Ok(result)
}

#[derive(Deserialize, Serialize)]
struct Cache {
    etag: String,
    data: String,
}
pub(crate) async fn query(
    client: &Client,
    dir: &Path,
    beta: bool,
) -> Result<Option<(Version, Release)>> {
    let path = dir.join("github.json");
    let cache = read_bounded(&path, MAX_METADATA * 2)
        .ok()
        .and_then(|data| serde_json::from_slice::<Cache>(&data).ok());
    let repo = REPOSITORY
        .strip_prefix("https://github.com/")
        .ok_or("Invalid GitHub repository")?;
    let mut req = client
        .get(format!(
            "https://api.github.com/repos/{repo}/releases?per_page=100"
        ))
        .timeout(Duration::from_secs(20))
        .header(header::ACCEPT, "application/vnd.github+json");
    if let Some(c) = &cache
        && !c.etag.is_empty()
        && c.etag.len() <= 256
        && newest(c.data.as_bytes(), beta).is_ok()
    {
        req = req.header(header::IF_NONE_MATCH, &c.etag);
    }
    let response = req.send().await?;
    if response.status() == StatusCode::NOT_MODIFIED {
        let c = cache.ok_or("Missing previous release metadata")?;
        return newest(c.data.as_bytes(), beta);
    }
    let etag = response
        .headers()
        .get(header::ETAG)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let data = body(response, MAX_METADATA).await?;
    let release = newest(&data, beta)?;
    atomic(
        &path,
        &serde_json::to_vec(&Cache {
            etag,
            data: String::from_utf8(data)?,
        })?,
    )?;
    Ok(release)
}
pub(crate) async fn manifest(
    client: &Client,
    release: &Release,
    target: &Target,
    v: &Version,
) -> Result<Vec<u8>> {
    let name = target.manifest_name();
    let expected = url(&v.to_string(), &name);
    let asset = release
        .assets
        .iter()
        .find(|a| {
            a.name == name
                && a.browser_download_url == expected
                && (1..=MAX_MANIFEST).contains(&a.size)
        })
        .ok_or("No official manifest for this operating system, ABI and package profile")?;
    let response = client
        .get(&expected)
        .timeout(Duration::from_secs(30))
        .send()
        .await?;
    let data = body(response, MAX_MANIFEST).await?;
    require(data.len() as u64 == asset.size, "Manifest length mismatch")?;
    Ok(data)
}

fn range_start(response: &Response, offset: u64, size: u64) -> Result<u64> {
    match response.status() {
        StatusCode::OK => Ok(0),
        StatusCode::PARTIAL_CONTENT if offset > 0 => {
            let expected = format!("bytes {offset}-{}/{size}", size - 1);
            require(
                response
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    == Some(expected.as_str()),
                "Wrong offset or length for resumed download",
            )?;
            Ok(offset)
        }
        status => Err(format!("GitHub download returned HTTP {status}").into()),
    }
}

pub(crate) async fn fetch(
    client: &Client,
    blob: &Blob,
    part: &Path,
    progress: impl Fn(u64),
) -> Result<()> {
    let previous = match part.symlink_metadata() {
        Ok(m) => {
            require(
                m.is_file() && m.len() <= blob.size,
                "Unsafe or oversized partial update",
            )?;
            m.len()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e.into()),
    };
    if previous == blob.size {
        progress(previous);
        return Ok(());
    }
    let mut request = client
        .get(&blob.url)
        .header(header::ACCEPT_ENCODING, "identity");
    if previous > 0 {
        request = request.header(header::RANGE, format!("bytes={previous}-"));
    }
    let mut response = request.send().await?;
    let mut done = range_start(&response, previous, blob.size)?;
    if let Some(n) = response.content_length() {
        require(n == blob.size - done, "Response length mismatch")?;
    }
    // A stale .part may be a hard link. Replace it with our own private inode
    // before accepting any bytes, preserving the previous prefix on failure.
    let mut temp =
        tempfile::NamedTempFile::new_in(part.parent().ok_or("Missing staging directory")?)?;
    if done > 0 {
        let mut prefix = std::fs::File::open(part)?.take(done);
        require(
            std::io::copy(&mut prefix, &mut temp)? == done,
            "Partial download changed. Retry.",
        )?;
    }
    let mut file = temp.persist(part)?;
    progress(done);
    while let Some(chunk) = response.chunk().await? {
        require(
            chunk.len() as u64 <= blob.size - done,
            "Package exceeds signed length",
        )?;
        file.write_all(&chunk)?;
        done += chunk.len() as u64;
        progress(done);
    }
    file.sync_all()?;
    require(done == blob.size, "Interrupted download. Retry to resume.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn android_build_suffix_does_not_advance_the_stable_version() {
        let releases =
            |tag| serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[]});
        let mut entries = vec![releases("v0.1.0"), releases("v0.1.0-android.4021")];
        let stable = |items: &[serde_json::Value]| {
            newest(&serde_json::to_vec(items).unwrap(), false)
                .unwrap()
                .unwrap()
                .0
        };
        let installed = version("0.1.0").unwrap();
        assert_eq!(stable(&entries), installed);
        entries.push(releases("v0.1.1"));
        assert!(stable(&entries) > installed);
        assert_eq!(stable(&entries), version("0.1.1").unwrap());
    }

    #[tokio::test]
    #[ignore = "published Android release and EXOFLOW_RELEASE_PUBLIC_KEY required"]
    async fn live_android_update_for_previous_version() {
        let dir = tempfile::tempdir().unwrap();
        let client = client().unwrap();
        let (v, release) = query(&client, dir.path(), false).await.unwrap().unwrap();
        let target = Target::new("android", "aarch64", "apk", "app").unwrap();
        let installed = version(&std::env::var("EXOFLOW_TEST_PREVIOUS").unwrap()).unwrap();
        assert_eq!(v.to_string(), env!("CARGO_PKG_VERSION"));
        let bytes = manifest(&client, &release, &target, &v).await.unwrap();
        let key = crate::PUBLIC_KEY.unwrap();
        let m = Manifest::from_release(&bytes, &target, &v, &installed, key).unwrap();
        release.check_assets(&m).unwrap();
        assert!(Manifest::from_release(&bytes, &target, &v, &v, key).is_err());
        println!("Verified Android update {installed} → {v}");
    }

    #[test]
    fn filters_channel_drafts_and_non_semver() {
        let row =
            |v: &str, d, p| serde_json::json!({"tag_name":v,"draft":d,"prerelease":p,"assets":[]});
        let data = serde_json::to_vec(&[
            row("v8.0.0", true, false),
            row("v2.0.0-beta.1", false, false),
            row("v1.0.10", false, false),
            row("v1.0.2", false, false),
            row("v1.8.0", false, true),
            row("main", false, false),
        ])
        .unwrap();
        assert_eq!(
            newest(&data, false).unwrap().unwrap().0.to_string(),
            "1.0.10"
        );
        assert_eq!(
            newest(&data, true).unwrap().unwrap().0.to_string(),
            "2.0.0-beta.1"
        );
    }

    #[tokio::test]
    async fn interrupted_download_resumes_only_with_correct_range() {
        use std::io::Read;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let blob = Blob {
            size: 10,
            url: format!("http://{}", listener.local_addr().unwrap()),
            sha256: String::new(),
        };
        let handle = std::thread::spawn(move || {
            for (i, (status, body)) in [
                ("200 OK", "abc"),
                (
                    "206 Partial Content\r\nContent-Range: bytes 4-9/10",
                    "efghij",
                ),
                (
                    "206 Partial Content\r\nContent-Range: bytes 3-9/10",
                    "defghij",
                ),
            ]
            .iter()
            .enumerate()
            {
                let (mut socket, _) = listener.accept().unwrap();
                let mut buf = [0; 2048];
                let n = socket.read(&mut buf).unwrap();
                if i > 0 {
                    assert!(
                        String::from_utf8_lossy(&buf[..n])
                            .to_lowercase()
                            .contains("range: bytes=3-")
                    );
                }
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        let client = Client::builder().no_proxy().build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("part");
        for _ in 0..2 {
            assert!(fetch(&client, &blob, &path, |_| {}).await.is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        }
        fetch(&client, &blob, &path, |_| {}).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdefghij");
        handle.join().unwrap();
    }
}
