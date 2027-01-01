//! DPAPI binds the wrapping key to the logged-in user on this machine.
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::Zeroize;

pub(super) fn transform(protect: bool, bytes: &[u8]) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(super::invalid)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI treats the input blob as read-only for the duration of
    // this call. It allocates the output blob for the caller with LocalAlloc.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return Err(io::Error::other(
            "Could not access this Windows user's credential store.",
        ));
    }
    // SAFETY: DPAPI returned a valid, owned block of cbData bytes. Clear the
    // transient unprotected key before returning the block to the OS.
    unsafe {
        let buf = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let value = buf.to_vec();
        buf.zeroize();
        LocalFree(out.pbData.cast());
        Ok(value)
    }
}
