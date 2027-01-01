// Offline bootstrap for installations predating the signed updater.
// The signed helper carries one immutable patch. The platform bridge checks
// SHA-256 before calling us and before exporting the result.
use std::fs::File;
use std::os::fd::BorrowedFd;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn require(ok: bool, error: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(error.into()) }
}

#[path = "../../../../exoflow-tui/crates/exoflow-updater/src/delta.rs"]
mod delta;

fn apply(input: BorrowedFd<'_>, output: BorrowedFd<'_>) -> Result<()> {
    let base = File::from(input.try_clone_to_owned()?);
    let out = File::from(output.try_clone_to_owned()?);
    delta::reconstruct(
        base,
        include_bytes!(env!("EXOFLOW_PATCH")).as_slice(),
        &out,
        env!("EXOFLOW_TARGET_BYTES").parse()?,
        |_| Ok(()),
    )?;
    out.sync_all()?;
    Ok(())
}

/// # Safety
/// The caller must hold both open descriptors throughout this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_exocode_exoflowpatch_Patch_rebuild(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
    input: i32,
    output: i32,
) -> u8 {
    if input < 0 || output < 0 {
        return 0;
    }
    unsafe {
        apply(
            BorrowedFd::borrow_raw(input),
            BorrowedFd::borrow_raw(output),
        )
        .is_ok() as u8
    }
}
