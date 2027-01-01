//! Install versioned Ubuntu data from the signed APK. Only Android's package
//! manager installs executable code. The guest home survives rootfs upgrades.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const TUI: &str = "home/exoflow/.local/bin/exoflow-tui";
const BIND: &str = "/opt/exoflow";
const HOME: &str = "/home/exoflow";
fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
fn relative(path: &str) -> io::Result<&str> {
    if path.len() > 4096
        || path.contains(['\0', '\\'])
        || path.split('/').any(|s| matches!(s, "" | "." | ".."))
    {
        Err(invalid("Unsafe guest path"))
    } else {
        Ok(path)
    }
}
fn directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata()?.is_dir() => {
            Ok(())
        }
        Err(e) => Err(e),
    }
}
fn parent(root: &Path, path: &str) -> io::Result<()> {
    let mut next = root.to_owned();
    let parts = path.split('/');
    for name in parts.take(path.matches('/').count()) {
        next.push(name);
        directory(&next)?;
    }
    Ok(())
}
fn text<'a>(entry: &'a Value, key: &str) -> io::Result<&'a str> {
    entry[key]
        .as_str()
        .ok_or_else(|| invalid("Invalid Ubuntu file descriptor"))
}

#[derive(Clone)]
pub struct Runtime {
    pub base: PathBuf,
    pub libs: PathBuf,
    pub id: String,
}
impl Runtime {
    fn image(&self) -> PathBuf {
        self.base.join(format!("ubuntu-{}", self.id))
    }
    fn home(&self) -> PathBuf {
        self.base.join("home")
    }
    pub fn ready(&self) -> bool {
        let img = self.image();
        img.join("etc/os-release").symlink_metadata().is_ok()
            && img.join("usr/bin/env").is_symlink()
            && self.home().join(".local/bin/exoflow-tui").is_symlink()
            && fs::read_to_string(img.join(".installed")).is_ok_and(|s| s == self.id)
    }
    pub fn prepare<R: Read>(
        &self,
        manifest: &[u8],
        open: impl Fn(&str) -> io::Result<R>,
        progress: impl Fn(u64, u64) -> io::Result<()>,
        free: u64,
    ) -> io::Result<()> {
        if hex::encode(Sha256::digest(manifest)) != self.id {
            return Err(invalid("Ubuntu manifest changed"));
        }
        let meta: Value = serde_json::from_slice(manifest)?;
        let files = meta["files"]
            .as_array()
            .ok_or_else(|| invalid("Missing Ubuntu files"))?;
        let dirs = meta["dirs"]
            .as_array()
            .ok_or_else(|| invalid("Missing Ubuntu directories"))?;
        if meta["schema"] != 1
            || !text(&meta, "version")?.starts_with("24.04")
            || files.len() > 100_000
            || dirs.len() > 100_000
        {
            return Err(invalid("Unsupported Ubuntu image"));
        }
        let mut total = 0u64;
        let mut required = 8 * 1024 * 1024;
        let mut names = HashSet::new();
        for entry in files {
            let path = relative(text(entry, "path")?)?;
            if !names.insert(path)
                || ["lib", "link", "asset"]
                    .iter()
                    .filter(|k| entry[**k].is_string())
                    .count()
                    != 1
            {
                return Err(invalid("Duplicate or invalid Ubuntu file"));
            }
            if entry["link"].is_string() {
                continue;
            }
            let size = entry["size"]
                .as_u64()
                .filter(|&n| n <= 256 * 1024 * 1024)
                .ok_or_else(|| invalid("Invalid Ubuntu file size"))?;
            total += size;
            if entry["asset"].is_string() {
                required += size + 4096;
            }
        }
        if total > 1024 * 1024 * 1024 || required > free {
            return Err(invalid("Insufficient storage for Ubuntu"));
        }
        for key in [TUI, "usr/bin/env", "etc/os-release"] {
            if !names.contains(key) {
                return Err(invalid("Ubuntu image is incomplete"));
            }
        }
        directory(&self.base)?;
        let stage = self.base.join("installing");
        if let Ok(m) = stage.symlink_metadata() {
            if !m.is_dir() {
                return Err(invalid("Invalid Ubuntu staging directory"));
            }
            fs::remove_dir_all(&stage)?;
        }
        fs::create_dir(&stage)?;
        for d in dirs {
            let path = relative(
                d.as_str()
                    .ok_or_else(|| invalid("Invalid Ubuntu directory"))?,
            )?;
            parent(&stage, path)?;
            directory(&stage.join(path))?;
        }
        for d in ["home/exoflow", "opt/exoflow", "proc", "tmp", "dev"] {
            parent(&stage, d)?;
            directory(&stage.join(d))?;
        }
        let mut done = 0;
        let mut buf = [0u8; 32768];
        let mut links = vec![];
        for entry in files {
            let path = text(entry, "path")?;
            parent(&stage, path)?;
            if let Some(target) = entry["link"].as_str() {
                if path == TUI || target.is_empty() || target.len() > 4096 || target.contains('\0')
                {
                    return Err(invalid("Invalid Ubuntu link"));
                }
                // Links are created last. No later write can follow a guest symlink.
                links.push((path, target.to_owned()));
                continue;
            }
            let size = entry["size"].as_u64().unwrap();
            let mut dst = None;
            let mut input: Box<dyn Read + '_> = if let Some(lib) = entry["lib"].as_str() {
                if !lib.starts_with("lib") || !lib.ends_with(".so") || lib.contains('/') {
                    return Err(invalid("Invalid packaged library"));
                }
                let src = self.libs.join(lib);
                if !src.symlink_metadata()?.is_file() {
                    return Err(invalid("Missing packaged library"));
                }
                links.push((path, format!("{BIND}/{lib}")));
                Box::new(File::open(src)?)
            } else {
                let asset = relative(text(entry, "asset")?)?;
                if !asset.starts_with("ubuntu/data/") || path == TUI {
                    return Err(invalid("Invalid Ubuntu asset"));
                }
                dst = Some(File::create_new(stage.join(path))?);
                Box::new(open(asset)?)
            };
            let mut sha = Sha256::new();
            let mut count = 0;
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                count += n as u64;
                if count > size {
                    return Err(invalid("Ubuntu file too large"));
                }
                sha.update(&buf[..n]);
                if let Some(out) = dst.as_mut() {
                    out.write_all(&buf[..n])?;
                }
                done += n as u64;
                progress(done, total)?;
            }
            if size != count || hex::encode(sha.finalize()) != text(entry, "sha256")? {
                return Err(invalid("Ubuntu image verification failed"));
            }
        }
        let mut tui = None;
        for (path, target) in links {
            if path == TUI {
                tui = Some(target.clone());
            }
            symlink(target, stage.join(path))?;
        }
        let tui = tui.ok_or_else(|| invalid("No packaged TUI"))?;
        // Keep the user's entire Ubuntu home outside the generated image. Only
        // our managed link is updated. No imported data or workspace is replaced.
        let home = self.home();
        directory(&home)?;
        for path in [".local", ".local/bin", "workspace"] {
            directory(&home.join(path))?;
        }
        let bin = home.join(".local/bin/exoflow-tui");
        if bin.symlink_metadata().is_ok() && !fs::read_link(&bin).is_ok_and(|p| p.starts_with(BIND))
        {
            return Err(invalid("Existing exoflow-tui is not managed by ExoFlow"));
        }
        let temp = home.join(".local/bin/.exoflow-next");
        if temp.is_symlink() {
            fs::remove_file(&temp)?;
        }
        symlink(tui, &temp)?;
        let image = self.image();
        File::create_new(stage.join(".installed"))?.write_all(self.id.as_bytes())?;
        progress(total, total)?;
        // A complete existing revision is normally reused by start(). A repair
        // of that revision preserves the prior image until the rename succeeds.
        let previous = self.base.join("previous");
        if previous.symlink_metadata().is_ok() {
            fs::remove_dir_all(&previous)?;
        }
        if image.symlink_metadata().is_ok() {
            fs::rename(&image, &previous)?
        }
        if let Err(err) = fs::rename(&stage, &image) {
            if previous.is_dir() {
                let _ = fs::rename(&previous, &image);
            }
            return Err(err);
        }
        fs::rename(temp, bin)?;
        if !self.ready() {
            return Err(invalid("Invalid Ubuntu runtime"));
        }
        if previous.is_dir() {
            let _ = fs::remove_dir_all(previous);
        }
        Ok(())
    }

    /// Honor only numeric nameservers from the active network. Never
    /// substitute a public DNS service when Android reports no addresses.
    pub fn dns(&self, addresses: &str) -> io::Result<()> {
        use std::net::IpAddr;
        let mut resolvers = String::new();
        for ip in addresses
            .lines()
            .filter_map(|line| line.parse::<IpAddr>().ok())
            .filter(|ip| !ip.is_unspecified() && !ip.is_multicast())
            .take(3)
        {
            resolvers.push_str(&format!("nameserver {ip}\n"));
        }
        let path = self.image().join("etc");
        if !path.symlink_metadata()?.is_dir() {
            return Err(invalid("Invalid Ubuntu network directory"));
        }
        let next = path.join(".exoflow-resolv");
        if let Ok(m) = next.symlink_metadata() {
            if !m.is_file() {
                return Err(invalid("Invalid DNS staging path"));
            }
            fs::remove_file(&next)?;
        }
        File::create_new(&next)?.write_all(resolvers.as_bytes())?;
        fs::rename(next, path.join("resolv.conf"))
    }

    pub fn command(&self) -> io::Result<Command> {
        let image = self.image();
        let tmp = self.base.join("tmp");
        directory(&tmp)?;
        for name in ["libproot.so", "libproot_loader.so"] {
            if !self.libs.join(name).symlink_metadata()?.is_file() {
                return Err(invalid("Missing PRoot library"));
            }
        }
        let mut cmd = Command::new(self.libs.join("libproot.so"));
        cmd.env_clear()
            .current_dir(&tmp)
            .env("LD_LIBRARY_PATH", &self.libs)
            .env("PROOT_LOADER", self.libs.join("libproot_loader.so"))
            .env("PROOT_TMP_DIR", &tmp)
            .env("TMPDIR", &tmp)
            .args(["--kill-on-exit", "-r"])
            .arg(image)
            .arg("-b")
            .arg(format!("{}:{BIND}", self.libs.display()))
            .arg("-b")
            .arg(format!("{}:{HOME}", self.home().display()))
            .args([
                "-b",
                "/dev/null",
                "-b",
                "/dev/urandom",
                "-b",
                "/dev/random",
                "-b",
                "/proc",
                "-w",
                "/home/exoflow/workspace",
                "/usr/bin/env",
                "-i",
                "HOME=/home/exoflow",
                "USER=exoflow",
                "LOGNAME=exoflow",
                "SHELL=/bin/bash",
                "TMPDIR=/tmp",
                "TERM=xterm-256color",
                "LANG=C.UTF-8",
                "PATH=/home/exoflow/.local/bin:/usr/local/bin:/usr/bin:/bin",
                "SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt",
                "EXOFLOW_BOOTSTRAP_STDIN=1",
            ]);
        cmd.args(["/home/exoflow/.local/bin/exoflow-tui", "--allow-remote"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(cmd)
    }
}
