//! Linux Secret Service. The vault file carries an opaque item handle.
//! Only the derived lookup attributes are exposed in the process arguments.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const TOOL: &str = "/usr/bin/secret-tool";
const LIMIT: usize = 128;
const TIMEOUT: Duration = Duration::from_secs(5);

fn trusted_helper() -> bool {
    fs::symlink_metadata(TOOL).is_ok_and(|m| {
        m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0 && m.mode() & 0o111 != 0
    })
}

// Do not let libdbus auto-launch a server or accept a non-local bus address.
fn local_bus() -> Option<String> {
    env::var("DBUS_SESSION_BUS_ADDRESS").ok().filter(|s| {
        !s.contains(';') && (s.starts_with("unix:path=/") || s.starts_with("unix:abstract="))
    })
}

pub(super) fn available() -> bool {
    if cfg!(test) {
        // Unit tests of provider APIs must never touch desktop accounts.
        return false;
    }
    if env::var_os("EXOFLOW_KEYRING").is_some_and(|v| v == "secret-service") {
        // A required backend must fail closed, even if its helper is missing.
        return true;
    }
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|k| env::var_os(k).is_some_and(|v| !v.is_empty()))
        && local_bus().is_some()
        && trusted_helper()
}

fn invalid() -> io::Error {
    io::Error::other(
        "Cannot access the ExoFlow vault key. Check the desktop keyring and secret-tool.",
    )
}

fn handle_text(handle: &[u8]) -> io::Result<&str> {
    if handle.len() != 32
        || !handle
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return Err(invalid());
    }
    std::str::from_utf8(handle).map_err(|_| invalid())
}

fn run(
    command: &mut Command,
    input: Option<&[u8]>,
    timeout: Duration,
) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| {
        // A key is smaller than a single pipe write. Dropping stdin signals EOF.
        if let Some(bytes) = input {
            child.stdin.take().ok_or_else(invalid)?.write_all(bytes)?;
        }
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    return Err(invalid());
                }
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Desktop keyring timed out",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Never wait for an inherited descriptor after the helper exits.
        use nix::fcntl::{FcntlArg, OFlag, fcntl};
        let out = child.stdout.take().ok_or_else(invalid)?;
        fcntl(&out, FcntlArg::F_SETFL(OFlag::O_NONBLOCK))?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(257));
        out.take(257).read_to_end(&mut bytes)?;
        if bytes.len() > 256 {
            return Err(invalid());
        }
        Ok(bytes)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn tool(action: &str, handle: &[u8], input: Option<&[u8]>) -> io::Result<Zeroizing<Vec<u8>>> {
    let id = handle_text(handle)?;
    let bus = local_bus().ok_or_else(invalid)?;
    if !trusted_helper() {
        return Err(invalid());
    }
    let mut cmd = Command::new(TOOL);
    cmd.env_clear()
        .current_dir("/")
        .env("PATH", "/usr/bin:/bin")
        .env("DBUS_SESSION_BUS_ADDRESS", bus)
        .arg(action);
    if input.is_some() {
        cmd.arg("--label=ExoFlow Agent credential key");
    }
    cmd.args(["application", "exoflow", "vault", id]);
    run(&mut cmd, input, TIMEOUT)
}

pub(super) fn transform(protect: bool, bytes: &[u8]) -> io::Result<Vec<u8>> {
    if protect {
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err(invalid());
        }
        let mut random = [0_u8; 16];
        aws_lc_rs::rand::fill(&mut random).map_err(|_| invalid())?;
        let handle = format!("{:032x}", u128::from_be_bytes(random)).into_bytes();
        let encoded = Zeroizing::new(STANDARD.encode(bytes));
        tool("store", &handle, Some(encoded.as_bytes()))?;
        Ok(handle)
    } else {
        let value = tool("lookup", bytes, None)?;
        let key = STANDARD.decode(&*value).map_err(|_| invalid())?;
        if key.is_empty() || key.len() > LIMIT {
            drop(Zeroizing::new(key));
            return Err(invalid());
        }
        Ok(key)
    }
}

pub(super) fn forget(handle: &[u8]) -> io::Result<()> {
    tool("clear", handle, None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_handles_before_calling_the_service() {
        assert!(!available());
        assert!(transform(true, &[]).is_err());
        assert!(transform(true, &[0; LIMIT + 1]).is_err());
        for invalid in [b"".as_slice(), b"other", &[b'-'; 32], &[b'Z'; 32]] {
            assert!(transform(false, invalid).is_err());
            assert!(forget(invalid).is_err());
        }
    }

    #[test]
    fn timeout_and_oversized_output_are_errors() {
        assert_eq!(
            run(
                Command::new("/bin/sleep").arg("10"),
                None,
                Duration::from_millis(40)
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(run(Command::new("/usr/bin/printf").arg("%300d"), None, TIMEOUT).is_err());
    }
}
