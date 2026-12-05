//! The C ABI (`bindings/c`, compiled into this target from its source) on arbitrary bytes: valid UTF-8 gives
//! `OPENANONYMIZER_OK` and the same JSON as the Rust API, anything else `OPENANONYMIZER_ERR_INVALID_UTF8` and NULL;
//! never a panic across the boundary, never an internal error.
#![no_main]

#[allow(dead_code, unsafe_code, clippy::all)]
#[path = "../../bindings/c/src/lib.rs"]
mod cabi;

use cabi::*;
use libfuzzer_sys::fuzz_target;
use std::ffi::CStr;
use std::sync::LazyLock;

struct Handle(*mut OpenAnonymizerRedactor);
// SAFETY: the C ABI documents a redactor handle as immutable and thread-safe, so it may move between threads.
unsafe impl Send for Handle {}
// SAFETY: for the same reason, threads may use one handle at the same time.
unsafe impl Sync for Handle {}

static HANDLE: LazyLock<Handle> = LazyLock::new(|| {
    let p = openanonymizer_redactor_new();
    assert!(!p.is_null());
    Handle(p)
});

/// The Rust API the C ABI must agree with, built once like the handle.
static REF: LazyLock<openanonymizer_core::Redactor> = LazyLock::new(openanonymizer_core::Redactor::new);

fuzz_target!(|data: &[u8]| {
    let mut status = -1i32;
    // SAFETY: a live handle, `data.len()` readable bytes and a writable status.
    let out = unsafe { openanonymizer_redact_json(HANDLE.0, data.as_ptr().cast(), data.len(), &mut status) };
    match std::str::from_utf8(data) {
        Ok(text) => {
            assert_eq!(status, OPENANONYMIZER_OK);
            assert!(!out.is_null());
            // SAFETY: a NUL-terminated string returned by the library, freed once below.
            let json = unsafe { CStr::from_ptr(out) }.to_str().expect("UTF-8 JSON").to_owned();
            // SAFETY: `out` came from openanonymizer_redact_json and is freed exactly once.
            unsafe { openanonymizer_string_free(out) };
            assert_eq!(json, REF.redact_text_json(text).expect("fuzz inputs are far below the size limit"));
        }
        Err(_) => {
            assert_eq!(status, OPENANONYMIZER_ERR_INVALID_UTF8);
            assert!(out.is_null());
        }
    }
    // a NULL status pointer is allowed
    // SAFETY: as above, with status NULL.
    let out = unsafe { openanonymizer_redact_json(HANDLE.0, data.as_ptr().cast(), data.len(), std::ptr::null_mut()) };
    assert_eq!(out.is_null(), std::str::from_utf8(data).is_err());
    // SAFETY: `out` came from openanonymizer_redact_json and is freed exactly once (NULL is accepted).
    unsafe { openanonymizer_string_free(out) };
});
