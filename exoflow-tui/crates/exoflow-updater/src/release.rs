//! Offline release packaging entry point. No credentials on the command line.
use exoflow_updater::{Result, manifest::Target, tools};
use std::path::{Path, PathBuf};

const USAGE:&str="exoflow-release keygen KEY_FILE | public KEY_FILE
exoflow-release sign KEY_FILE OS ABI KIND PROFILE VERSION ARTIFACT DESTINATION [BASE_VERSION BASE_FILE]...
exoflow-release verify PUBLIC_KEY_HEX OS ABI KIND PROFILE VERSION DIRECTORY [BASE_VERSION BASE_FILE]...";

fn run(args: &[String]) -> Result<()> {
    match args {
        [action, path] if action == "keygen" => println!("{}", tools::keygen(Path::new(path))?),
        [action, path] if action == "public" => println!("{}", tools::public(Path::new(path))?),
        [action, key, os, abi, kind, profile, v, rest @ ..]
            if action == "sign" || action == "verify" =>
        {
            let target = Target::new(os, abi, kind, profile)?;
            let count = if action == "sign" { 2 } else { 1 };
            if rest.len() < count || !(rest.len() - count).is_multiple_of(2) {
                return Err(USAGE.into());
            }
            let bases = rest[count..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[version, path]| (version.clone(), PathBuf::from(path)))
                .collect::<Vec<_>>();
            let m = if action == "sign" {
                tools::bundle(
                    Path::new(key),
                    &target,
                    v,
                    Path::new(&rest[0]),
                    Path::new(&rest[1]),
                    &bases,
                )?
            } else {
                tools::verify(key, &target, v, Path::new(&rest[0]), &bases)?
            };
            println!(
                "Verified {} v{} · {} bytes · {} direct deltas",
                target.name(),
                m.version,
                m.package.size,
                m.deltas.len()
            );
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
fn main() {
    if let Err(e) = run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
