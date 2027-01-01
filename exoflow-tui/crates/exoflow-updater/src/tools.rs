//! Offline release signing and CI verification. Build only with release-tools.
use crate::{Result, delta, manifest::*, read_bounded, require, stage};
use aws_lc_rs::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

pub fn keygen(path: &Path) -> Result<String> {
    let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map_err(|_| "Key generation failed")?;
    let mut file = NamedTempFile::new_in(path.parent().ok_or("Missing signing directory")?)?;
    file.write_all(key.as_ref())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    public(path)
}
fn read_key(path: &Path) -> Result<Ed25519KeyPair> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        require(
            path.symlink_metadata()?.permissions().mode() & 0o077 == 0,
            "Signing key must be private (chmod 600)",
        )?;
    }
    let bytes = Zeroizing::new(read_bounded(path, 4096)?);
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| "Invalid Ed25519 PKCS#8 release key".into())
}
pub fn public(path: &Path) -> Result<String> {
    Ok(hex::encode(read_key(path)?.public_key().as_ref()))
}
fn digest(path: &Path, v: &str, name: &str) -> Result<Blob> {
    let (size, sha256) = inspect(path)?;
    Ok(Blob {
        size,
        sha256,
        url: url(v, name),
    })
}
fn sign(m: &Manifest, key: &Ed25519KeyPair) -> Result<Vec<u8>> {
    let signed = serde_json::to_string(m)?;
    let signature = hex::encode(key.sign(signed.as_bytes()).as_ref());
    Ok(serde_json::to_vec(&Envelope { signed, signature })?)
}
fn checksums(dir: &Path, m: &Manifest) -> Result<String> {
    let name = m.target.manifest_name();
    let (_, hash) = inspect(&dir.join(&name))?;
    let mut lines = format!(
        "{hash}  {name}\n{}  {}\n",
        m.package.sha256,
        m.target.asset_name(&m.version)
    );
    for d in &m.deltas {
        lines.push_str(&format!(
            "{}  {}\n",
            d.patch.sha256,
            m.target.patch_name(&m.version, &d.base_version)
        ));
    }
    Ok(lines)
}
pub fn bundle(
    key: &Path,
    target: &Target,
    v: &str,
    artifact: &Path,
    output: &Path,
    bases: &[(String, PathBuf)],
) -> Result<Manifest> {
    let signing = read_key(key)?;
    let expected = version(v)?;
    require(
        bases.len() <= 4,
        "Select up to three recent bases and one older compatibility anchor",
    )?;
    let mut previous = std::collections::HashSet::new();
    for (label, path) in bases {
        let base = version(label)?;
        require(
            base < expected && previous.insert(base),
            "Supply unique older base versions",
        )?;
        inspect(path)?;
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    require(
        output.symlink_metadata().is_err(),
        "Use a fresh destination for release assets",
    )?;
    let temp = tempfile::tempdir_in(parent)?;
    let dir = temp.path();
    let name = target.asset_name(v);
    let copied = dir.join(&name);
    let package = digest(artifact, v, &name)?;
    fs::copy(artifact, &copied)?;
    require(
        matches_file(&copied, package.size, &package.sha256),
        "Input artifact changed while packaging",
    )?;
    let mut deltas = Vec::new();
    for (base_version, path) in bases {
        let (base_size, base_sha256) = inspect(path)?;
        let name = target.patch_name(v, base_version);
        let patch_path = dir.join(&name);
        delta::generate(
            File::open(path)?,
            File::open(&copied)?,
            File::create(&patch_path)?,
        )?;
        if patch_path.metadata()?.len() >= package.size {
            fs::remove_file(&patch_path)?;
            continue;
        }
        let patch = digest(&patch_path, v, &name)?;
        deltas.push(Delta {
            base_version: base_version.clone(),
            base_size,
            base_sha256,
            patch,
        });
    }
    let m = Manifest {
        schema: 1,
        version: v.into(),
        target: target.clone(),
        package,
        deltas,
    };
    m.validate(target, &expected)?;
    fs::write(dir.join(target.manifest_name()), sign(&m, &signing)?)?;
    fs::write(
        dir.join(format!("{}.sha256", target.name())),
        checksums(dir, &m)?,
    )?;
    verify(
        &hex::encode(signing.public_key().as_ref()),
        target,
        v,
        dir,
        bases,
    )?;
    fs::rename(temp.path(), output)?;
    Ok(m)
}

pub fn verify(
    public: &str,
    target: &Target,
    v: &str,
    dir: &Path,
    bases: &[(String, PathBuf)],
) -> Result<Manifest> {
    let manifest = read_bounded(&dir.join(target.manifest_name()), MAX_MANIFEST)?;
    let m = Manifest::parse(&manifest, public)?;
    m.validate(target, &version(v)?)?;
    let path = dir.join(target.asset_name(v));
    require(
        matches_file(&path, m.package.size, &m.package.sha256),
        "Full release verification failed",
    )?;
    let workspace = tempfile::tempdir()?;
    for d in &m.deltas {
        let (_, base) = bases
            .iter()
            .find(|(ver, _)| *ver == d.base_version)
            .ok_or_else(|| format!("Missing v{} base for CI verification", d.base_version))?;
        let patch = dir.join(target.patch_name(v, &d.base_version));
        stage::apply(base, &patch, d, &workspace.path().join("check"), &m, |_| {
            Ok(())
        })?;
    }
    let checksum = read_bounded(&dir.join(format!("{}.sha256", target.name())), 8192)?;
    require(
        checksum == checksums(dir, &m)?.as_bytes(),
        "Checksum inventory mismatch",
    )?;
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_version_downgrade_wrong_key_and_relabelled_package_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("key");
        let pk = keygen(&key).unwrap();
        assert!(keygen(&key).is_err());
        let target = Target::new("linux", "x86_64", "deb", "both").unwrap();
        let artifact = dir.path().join("file");
        fs::write(&artifact, b"test release").unwrap();
        let output = dir.path().join("out");
        let v = version("2.0.0").unwrap();
        bundle(&key, &target, "2.0.0", &artifact, &output, &[]).unwrap();
        let bytes = fs::read(output.join(target.manifest_name())).unwrap();
        let old = version("0.2.3").unwrap();
        assert!(Manifest::from_release(&bytes, &target, &v, &old, &pk).is_ok());
        for base in ["2.0.0", "3.0.0"] {
            assert!(
                Manifest::from_release(&bytes, &target, &v, &version(base).unwrap(), &pk).is_err()
            );
        }
        let other = keygen(&dir.path().join("other")).unwrap();
        assert!(Manifest::from_release(&bytes, &target, &v, &old, &other).is_err());
        let arm = Target::new("linux", "aarch64", "deb", "both").unwrap();
        assert!(Manifest::from_release(&bytes, &arm, &v, &old, &pk).is_err());
        let mut changed: Envelope = serde_json::from_slice(&bytes).unwrap();
        changed.signed = changed.signed.replace("2.0.0", "2.0.1");
        assert!(Manifest::parse(&serde_json::to_vec(&changed).unwrap(), &pk).is_err());
    }
    #[test]
    fn direct_delta_across_versions_verifies_base_patch_and_target_before_publish() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let key = root.join("release-key");
        let pk = keygen(&key).unwrap();
        let base = root.join("old");
        let old: Vec<u8> = (0..520_000).map(|n| (n % 251) as u8).collect();
        fs::write(&base, &old).unwrap();
        let mut next = old.clone();
        next.extend_from_slice(b"updated");
        let path = root.join("new");
        fs::write(&path, &next).unwrap();
        let bases = [("0.1.0".to_owned(), base.clone())];
        for (os, kind, profile) in [
            ("android", "apk", "app"),
            ("linux", "deb", "both"),
            ("windows", "exe", "app"),
            ("linux", "cli", "tui"),
        ] {
            let target = Target::new(os, "aarch64", kind, profile).unwrap();
            let output = root.join(kind);
            let mut m = bundle(&key, &target, "2.1.3", &path, &output, &bases).unwrap();
            assert_eq!(m.deltas.len(), 1);
            let installed = version("0.1.0").unwrap();
            assert!(m.choose(&installed, Some(&path)).is_none());
            let d = m.choose(&installed, Some(&base)).unwrap().clone();
            assert!(m.choose(&version("1.2.0").unwrap(), Some(&base)).is_none());
            let patch = output.join(target.patch_name("2.1.3", "0.1.0"));
            let out = root.join("installed");
            fs::write(&out, b"prior").unwrap();
            assert!(
                stage::apply(&base, &patch, &d, &out, &m, |_| Err("cancelled".into())).is_err()
            );
            assert_eq!(fs::read(&out).unwrap(), b"prior");
            let original = m.package.sha256.clone();
            m.package.sha256 = "0".repeat(64);
            assert!(stage::apply(&base, &patch, &d, &out, &m, |_| Ok(())).is_err());
            assert_eq!(fs::read(&out).unwrap(), b"prior");
            m.package.sha256 = original;
            stage::apply(&base, &patch, &d, &out, &m, |_| Ok(())).unwrap();
            assert_eq!(fs::read(&out).unwrap(), next);
            fs::write(&patch, b"truncated").unwrap();
            assert!(verify(&pk, &target, "2.1.3", &output, &bases).is_err());
            assert_eq!(fs::read(&base).unwrap(), old);
        }
    }
}
