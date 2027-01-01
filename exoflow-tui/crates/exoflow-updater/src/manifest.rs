//! The update key is a build-time trust anchor. Neither remote assets nor
//! files in a workspace may add or replace trusted signing keys.
use crate::{Result, require};
use aws_lc_rs::signature;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

pub const MAX_PACKAGE: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_MANIFEST: u64 = 64 * 1024;
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub fn version(s: &str) -> Result<Version> {
    let value = Version::parse(s)?;
    require(
        value.build.is_empty() && s.len() <= 96,
        "Unsupported version",
    )?;
    Ok(value)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub os: String,
    pub abi: String,
    pub kind: String,
    pub profile: String,
    pub package_id: String,
}
impl Target {
    pub fn new(os: &str, abi: &str, kind: &str, profile: &str) -> Result<Self> {
        require(
            matches!(abi, "aarch64" | "arm" | "x86" | "x86_64"),
            "Unknown ABI",
        )?;
        let id = match (os, kind, profile) {
            ("android", "apk", "app") => "dev.exocode.exocode_mobile",
            ("linux", "deb", "tui" | "app" | "both") => "exoflow",
            ("linux", "cli", "tui") => "exoflow",
            ("linux", "app", "app") => "exoflow-app",
            ("windows", "exe", "tui" | "app" | "both") => "exoflow",
            _ => return Err("Unsupported OS, package or profile".into()),
        };
        Ok(Self {
            os: os.into(),
            abi: abi.into(),
            kind: kind.into(),
            profile: profile.into(),
            package_id: id.into(),
        })
    }

    pub fn name(&self) -> String {
        format!(
            "exoflow-{}-{}-{}-{}",
            self.os, self.abi, self.kind, self.profile
        )
    }
    pub fn manifest_name(&self) -> String {
        format!("{}.json", self.name())
    }
    pub fn asset_name(&self, v: &str) -> String {
        let suffix = match self.kind.as_str() {
            "app" | "cli" => String::new(),
            k => format!(".{k}"),
        };
        format!("{}-v{v}{suffix}", self.name())
    }
    pub fn patch_name(&self, v: &str, base: &str) -> String {
        format!("{}-v{base}-to-v{v}.exopatch", self.name())
    }
}
pub fn url(v: &str, name: &str) -> String {
    format!("{REPOSITORY}/releases/download/v{v}/{name}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blob {
    pub size: u64,
    pub sha256: String,
    pub url: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delta {
    pub base_version: String,
    pub base_size: u64,
    pub base_sha256: String,
    pub patch: Blob,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u8,
    pub version: String,
    pub target: Target,
    pub package: Blob,
    pub deltas: Vec<Delta>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub signed: String,
    pub signature: String,
}

fn check_identity(size: u64, digest: &str) -> Result<()> {
    require(
        (1..=MAX_PACKAGE).contains(&size)
            && digest.len() == 64
            && digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "Invalid size or SHA-256",
    )
}

impl Manifest {
    pub fn validate(&self, target: &Target, expected: &Version) -> Result<()> {
        require(
            self.schema == 1 && self.target == *target && &version(&self.version)? == expected,
            "Release identity mismatch",
        )?;
        require(
            self.package.url == url(&self.version, &target.asset_name(&self.version)),
            "Full package did not match official release",
        )?;
        check_identity(self.package.size, &self.package.sha256)?;
        require(self.deltas.len() <= 4, "Too many delta bases")?;
        let mut bases = std::collections::HashSet::new();
        for d in &self.deltas {
            let previous = version(&d.base_version)?;
            require(
                previous < *expected
                    && bases.insert(previous)
                    && d.patch.size < self.package.size
                    && d.patch.url
                        == url(
                            &self.version,
                            &target.patch_name(&self.version, &d.base_version),
                        ),
                "Invalid delta identity or size",
            )?;
            check_identity(d.base_size, &d.base_sha256)?;
            check_identity(d.patch.size, &d.patch.sha256)?;
        }
        Ok(())
    }
    pub fn parse(data: &[u8], public_key: &str) -> Result<Self> {
        require(
            data.len() as u64 <= MAX_MANIFEST,
            "Oversized release manifest",
        )?;
        let envelope: Envelope = serde_json::from_slice(data)?;
        let key = hex::decode(public_key)?;
        let sig = hex::decode(&envelope.signature)?;
        require(
            key.len() == 32 && sig.len() == 64,
            "Invalid signing key or signature",
        )?;
        signature::UnparsedPublicKey::new(&signature::ED25519, key)
            .verify(envelope.signed.as_bytes(), &sig)
            .map_err(|_| "Invalid release signature")?;
        Ok(serde_json::from_str(&envelope.signed)?)
    }
    pub fn from_release(
        data: &[u8],
        target: &Target,
        expected: &Version,
        installed: &Version,
        public_key: &str,
    ) -> Result<Self> {
        let manifest = Self::parse(data, public_key)?;
        manifest.validate(target, expected)?;
        require(
            expected > installed,
            "Same-version or downgrade update rejected",
        )?;
        Ok(manifest)
    }
    pub fn choose<'a>(&'a self, installed: &Version, base: Option<&Path>) -> Option<&'a Delta> {
        let d = self
            .deltas
            .iter()
            .find(|d| d.base_version == installed.to_string())?;
        if matches_file(base?, d.base_size, &d.base_sha256) {
            Some(d)
        } else {
            None
        }
    }
}

pub fn inspect(path: &Path) -> Result<(u64, String)> {
    let meta = path.symlink_metadata()?;
    require(
        meta.is_file() && (1..=MAX_PACKAGE).contains(&meta.len()),
        "Invalid artifact file size or type",
    )?;
    let mut reader = File::open(path)?.take(MAX_PACKAGE + 1);
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 65536];
    let mut length = 0u64;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        length += n as u64;
        digest.update(&buffer[..n]);
    }
    require(length == meta.len(), "File changed during verification")?;
    Ok((length, hex::encode(digest.finalize())))
}
pub fn matches_file(path: &Path, size: u64, sha: &str) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.len() == size && m.is_file())
        && inspect(path).is_ok_and(|(n, hash)| n == size && hash == sha)
}
