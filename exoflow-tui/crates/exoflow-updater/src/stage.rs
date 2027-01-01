//! Never modify a running executable. Installation belongs to the platform.
//! Stage downloads/reconstructions on the same filesystem as the cache.
use super::{
    Android, Inner, Result, Target, delta,
    manifest::{Delta, Manifest, matches_file},
    network, require,
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

fn prepare_directory(root: &Path, dir: &Path) -> Result<()> {
    use std::{io::ErrorKind, path::Component};
    let mut path = root.to_path_buf();
    require(
        root.is_absolute() && root.symlink_metadata()?.is_dir(),
        "Unsafe update storage root",
    )?;
    for part in dir.strip_prefix(root)?.components() {
        let Component::Normal(name) = part else {
            return Err("Unsafe update storage component".into());
        };
        path.push(name);
        if let Err(e) = path.symlink_metadata() {
            if e.kind() != ErrorKind::NotFound {
                return Err(e.into());
            }
            if let Err(create) = fs::create_dir(&path)
                && create.kind() != ErrorKind::AlreadyExists
            {
                return Err(create.into());
            }
        }
        require(
            path.symlink_metadata()?.is_dir(),
            "Unsafe update storage path",
        )?;
    }
    Ok(())
}

pub(crate) fn lock(dir: &Path) -> Result<File> {
    require(
        dir.is_absolute(),
        "Private update storage must be an absolute path",
    )?;
    // Android supplies HOME from Context.getFilesDir(). System-managed
    // ancestors above it may be aliases or inaccessible to the app UID.
    #[cfg(target_os = "android")]
    let root = PathBuf::from(std::env::var_os("HOME").ok_or("Missing Android files directory")?);
    #[cfg(target_os = "android")]
    require(
        dir == root.join("runtime/updates"),
        "Unexpected Android update directory",
    )?;
    #[cfg(not(target_os = "android"))]
    let root = dir.ancestors().last().ok_or("Invalid update directory")?;
    prepare_directory(root.as_ref(), dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    let path = dir.join("active.lock");
    if let Ok(info) = path.symlink_metadata() {
        require(info.is_file(), "Unsafe update lock")?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock()
        .map_err(|_| "Another update is active. Try again later.")?;
    Ok(file)
}
pub(crate) struct Installation {
    pub target: Target,
    pub signed: PathBuf,
    base: Option<PathBuf>,
    android: Android,
}
impl Installation {
    #[cfg(test)]
    pub(crate) fn android_test(target: Target, android: Android, dir: &Path) -> Self {
        Self {
            signed: dir.join(target.manifest_name()),
            target,
            base: android.apk.clone(),
            android,
        }
    }
    pub fn detect(dir: &Path, android: Android) -> Result<Self> {
        #[cfg(target_os = "android")]
        let exe = PathBuf::new(); // Package identity comes from Android, not app_process.
        #[cfg(not(target_os = "android"))]
        let exe = std::env::current_exe()?;
        let app = exe.file_stem().and_then(|s| s.to_str()) == Some("exoflow-app");
        let profile = if app { "app" } else { "tui" };
        let os = std::env::consts::OS;
        let arch = std::env::consts::ARCH;
        let cached = |target: &Target| Some(dir.join(target.asset_name(super::CURRENT)));
        let (target, base) = match os {
            "linux"
                if exe == Path::new("/usr/bin/exoflow")
                    || exe == Path::new("/usr/bin/exoflow-tui")
                    || exe == Path::new("/usr/bin/exoflow-app") =>
            {
                let p = super::read_bounded(Path::new("/usr/share/exoflow/profile"), 32)?;
                let label = std::str::from_utf8(&p)?.trim();
                require(
                    label == profile || label == "both",
                    "Installed package profile does not contain the running binary",
                )?;
                let t = Target::new(os, arch, "deb", label)?;
                let base = cached(&t);
                (t, base)
            }
            "linux" => (
                Target::new(os, arch, if app { "app" } else { "cli" }, profile)?,
                Some(exe),
            ),
            "windows" => {
                let t = Target::new(
                    os,
                    arch,
                    "exe",
                    option_env!("EXOFLOW_INSTALL_PROFILE").unwrap_or(profile),
                )?;
                let base = cached(&t);
                (t, base)
            }
            "android" => (Target::new(os, arch, "apk", "app")?, android.apk.clone()),
            _ => return Err("No updater for this platform".into()),
        };
        Ok(Self {
            signed: dir.join(target.manifest_name()),
            target,
            base,
            android,
        })
    }
    pub fn patch<'a>(&self, m: &'a Manifest) -> Option<&'a Delta> {
        m.choose(&super::version(super::CURRENT).ok()?, self.base.as_deref())
    }
    pub async fn stage(
        &self,
        worker: &Inner,
        http: &reqwest::Client,
        m: &Manifest,
        path: &Path,
        selected: Option<&Delta>,
    ) -> Result<()> {
        worker.active()?;

        let blob = selected.map_or(&m.package, |d| &d.patch);
        let partial = worker.dir.join(format!("{}.part", blob.sha256));
        worker.progress("Downloading", 0, blob.size);
        network::fetch(http, blob, &partial, |n| {
            worker.progress("Downloading", n, blob.size)
        })
        .await?;
        worker.active()?;
        worker.progress("Verifying", blob.size, blob.size);
        if !matches_file(&partial, blob.size, &blob.sha256) {
            fs::remove_file(&partial)?;
            return Err("Corrupt download discarded. Retry with the full package.".into());
        }
        if let Some(d) = selected {
            let base = self.base.as_deref().ok_or("Base is unavailable")?;
            worker.progress("Applying delta", 0, m.package.size);
            let result = apply(base, &partial, d, path, m, |n| {
                worker.active()?;
                worker.progress("Applying delta", n, m.package.size);
                Ok(())
            });
            if let Err(e) = result {
                worker.active()?;
                return Err(format!(
                    "Delta failed ({e}). Use the full package ({} bytes).",
                    m.package.size
                )
                .into());
            }
        } else {
            worker.active()?;
            fs::rename(&partial, path)?;
        }
        Ok(())
    }
    pub fn handoff(&self, m: &Manifest, path: &Path) -> Result<(String, bool)> {
        require(
            matches_file(path, m.package.size, &m.package.sha256),
            "Download and verify the update first",
        )?;
        match self.target.kind.as_str() {
            "apk" => {
                self.android
                    .install
                    .ok_or("Open the native Android app to install")?(path)?;
                Ok((
                    "Confirm the update in the Android package installer".into(),
                    false,
                ))
            }
            #[cfg(target_os = "linux")]
            "deb" => install_deb(path, m),
            #[cfg(target_os = "windows")]
            "exe" => {
                let status = std::process::Command::new(path).status()?;
                require(status.success(), "Installer cancelled or failed")?;
                Ok(("Installer reported success. Reopen ExoFlow.".into(), true))
            }
            #[cfg(target_os = "linux")]
            "cli" | "app" => {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
                Ok((
                    format!(
                        "Verified executable ready at {}. Close ExoFlow before replacing your standalone copy.",
                        path.display()
                    ),
                    false,
                ))
            }
            _ => Err("Unsupported installer".into()),
        }
    }
}

#[cfg(target_os = "linux")]
fn install_deb(path: &Path, m: &Manifest) -> Result<(String, bool)> {
    use std::process::Command;
    let arch = match m.target.abi.as_str() {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" => "i386",
        "arm" => "armhf",
        _ => return Err("Unknown Debian architecture".into()),
    };
    for (name, value) in [
        ("Package", m.target.package_id.as_str()),
        ("Version", m.version.as_str()),
        ("Architecture", arch),
    ] {
        let output = Command::new("/usr/bin/dpkg-deb")
            .arg("--field")
            .arg(path)
            .arg(name)
            .output()?;
        require(
            output.status.success() && std::str::from_utf8(&output.stdout)?.trim() == value,
            "Debian package identity mismatch",
        )?;
    }
    require(
        matches_file(path, m.package.size, &m.package.sha256),
        "Package changed during verification",
    )?;
    let pkexec = Path::new("/usr/bin/pkexec");
    if !pkexec.exists() {
        return Ok((
            format!(
                "Verified DEB ready at {}. Use the system package manager to install.",
                path.display()
            ),
            false,
        ));
    }
    let status = Command::new(pkexec)
        .args(["/usr/bin/apt", "install", "--"])
        .arg(path)
        .status()?;
    require(
        status.success(),
        "Package manager cancelled or failed. Verified package kept.",
    )?;
    Ok((
        "Package manager reported success. Restart ExoFlow.".to_owned(),
        true,
    ))
}

pub(crate) fn apply(
    base: &Path,
    patch: &Path,
    d: &Delta,
    out: &Path,
    m: &Manifest,
    progress: impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    require(
        matches_file(base, d.base_size, &d.base_sha256),
        "Exact base unavailable",
    )?;
    require(
        matches_file(patch, d.patch.size, &d.patch.sha256),
        "Invalid patch",
    )?;
    let mut temp = NamedTempFile::new_in(out.parent().ok_or("Missing staging directory")?)?;
    delta::reconstruct(
        File::open(base)?,
        BufReader::new(File::open(patch)?),
        &mut temp,
        m.package.size,
        progress,
    )?;
    temp.as_file().sync_all()?;
    require(
        matches_file(temp.path(), m.package.size, &m.package.sha256),
        "Reconstructed target differs from signed release",
    )?;
    temp.persist(out)?;
    Ok(())
}

#[cfg(all(test, unix))]
#[test]
fn android_files_root_allows_system_alias_but_rejects_child_links() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("data");
    fs::create_dir_all(real.join("pkg/files")).unwrap();
    let alias = tmp.path().join("user0");
    symlink(&real, &alias).unwrap();
    let root = alias.join("pkg/files");
    let dir = root.join("runtime/updates");
    prepare_directory(&root, &dir).unwrap();
    prepare_directory(&root, &dir).unwrap();
    assert!(dir.is_dir());
    assert!(prepare_directory(tmp.path(), &dir).is_err());
    fs::remove_dir_all(root.join("runtime")).unwrap();
    symlink(tmp.path(), root.join("runtime")).unwrap();
    assert!(prepare_directory(&root, &dir).is_err());
    assert!(!tmp.path().join("updates").exists());
    assert!(prepare_directory(&root, &root.join("../escape")).is_err());
}
