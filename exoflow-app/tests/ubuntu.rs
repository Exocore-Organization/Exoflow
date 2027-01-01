#![cfg(target_os = "linux")]
#[path = "../src/ubuntu.rs"]
mod ubuntu;

use sha2::{Digest, Sha256};
use std::{fs, io, path::PathBuf};
use ubuntu::Runtime;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires the prepared Ubuntu payload from scripts/prepare-ubuntu.py"]
fn verify_guest() {
    let payload = PathBuf::from(std::env::var_os("EXOFLOW_GUEST_DIR").expect("EXOFLOW_GUEST_DIR"));
    let scratch =
        Scratch(std::env::temp_dir().join(format!("exoflow-install-{}", std::process::id())));
    fs::create_dir(&scratch.0).unwrap();
    let bytes = fs::read(payload.join("assets/ubuntu/manifest.json")).unwrap();
    let rt = Runtime {
        base: scratch.0.join("runtime"),
        libs: payload.join("lib"),
        id: hex::encode(Sha256::digest(&bytes)),
    };
    let open = |asset: &str| fs::File::open(payload.join("assets").join(asset));
    let progress = |_, _| Ok(());
    assert!(rt.prepare(&bytes, open, progress, 0).is_err());
    assert!(
        rt.prepare(
            &bytes,
            open,
            |_, _| Err(io::Error::other("cancel")),
            u64::MAX
        )
        .is_err()
    );
    assert!(!rt.ready());
    assert!(
        rt.prepare(&bytes, |_| Ok(io::Cursor::new([0; 12])), progress, u64::MAX)
            .is_err()
    );
    assert!(!rt.ready());
    rt.prepare(&bytes, open, progress, u64::MAX).unwrap();
    assert!(rt.ready());
    let project = rt.base.join("home/workspace/project.txt");
    fs::write(&project, "keep").unwrap();
    rt.prepare(&bytes, open, progress, u64::MAX).unwrap();
    assert_eq!(fs::read(project).unwrap(), b"keep");
    let link = rt.base.join("home/.local/bin/exoflow-tui");
    assert_eq!(
        fs::read_link(link).unwrap(),
        PathBuf::from("/opt/exoflow/libubuntu_tui.so")
    );
    rt.dns("192.0.2.1\ninvalid\n0.0.0.0\n").unwrap();
    let root = rt.base.join(format!("ubuntu-{}", rt.id));
    assert_eq!(
        fs::read_to_string(root.join("etc/resolv.conf")).unwrap(),
        "nameserver 192.0.2.1\n"
    );
    assert!(
        fs::read_to_string(root.join("etc/os-release"))
            .unwrap()
            .contains("24.04")
    );
    let cmd = rt.command().unwrap();
    let args: Vec<_> = cmd.get_args().collect();
    assert!(args.iter().any(|v| *v == "EXOFLOW_BOOTSTRAP_STDIN=1"));
    assert_eq!(args[args.len() - 2], "/home/exoflow/.local/bin/exoflow-tui");
    assert_eq!(args.last().copied().unwrap(), "--allow-remote");
}
