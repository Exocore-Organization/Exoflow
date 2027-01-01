use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/exoflow-256.png");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let png = include_bytes!("assets/exoflow-256.png");
    // One 256px PNG in the Windows ICO directory. Zero denotes 256 pixels.
    let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 24, 0];
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes());
    ico.extend_from_slice(png);
    fs::write(dir.join("exoflow.ico"), ico).unwrap();
    fs::write(dir.join("app.rc"), "1 ICON \"exoflow.ico\"\n").unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let object = if msvc { "app.res" } else { "app.o" };
    let mut tool = if msvc {
        let mut cmd = Command::new("rc.exe");
        cmd.args(["/nologo", "/fo", "app.res", "app.rc"]);
        cmd
    } else {
        let bin = env::var_os("WINDRES").unwrap_or_else(|| {
            if cfg!(windows) {
                "windres".into()
            } else {
                "x86_64-w64-mingw32-windres".into()
            }
        });
        let mut cmd = Command::new(bin);
        cmd.args(["-i", "app.rc", "-O", "coff", "-o", object]);
        cmd
    };
    assert!(
        tool.current_dir(&dir)
            .status()
            .expect("Windows resource compiler")
            .success()
    );
    println!(
        "cargo:rustc-link-arg-bin=exoflow-app={}",
        dir.join(object).display()
    );
}
