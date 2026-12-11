//! C ABI for the `tefas` library. See `include/tefas_ffi.h`.
//!
//! Strings passed in must be NUL-terminated UTF-8. Every string handed back
//! (`out_*` pointers, `tefas_version`) is owned by the caller and must be
//! released with `tefas_free_string`. Functions return 0 on success and -1 on
//! error, with the message in `*out_err`.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use tefas::runtime::BlockingClient;
use tefas::{AppConfig, Operation};

/// Copies a borrowed C string into an owned `String`.
///
/// # Safety
///
/// `ptr` is null or points to a NUL-terminated string that stays valid and
/// unmodified for the duration of the call.
unsafe fn c_ptr_to_str(ptr: *const c_char) -> anyhow::Result<String> {
    if ptr.is_null() {
        return Err(anyhow::anyhow!("null string pointer"));
    }
    // SAFETY: non-null, and the caller guarantees a valid NUL-terminated string.
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|_| anyhow::anyhow!("input is not valid UTF-8"))?;
    Ok(s.to_string())
}

/// Stores `value` as a newly allocated C string in `*dst` (if `dst` is not
/// null). Returns `false`, writing nothing, when `value` contains a NUL byte,
/// which a C string cannot hold.
///
/// # Safety
///
/// `dst` is null or valid for writing one pointer.
unsafe fn set_out_ptr(dst: *mut *mut c_char, value: String) -> bool {
    let Ok(c) = CString::new(value) else {
        return false;
    };
    if !dst.is_null() {
        // SAFETY: non-null, and the caller guarantees it is writable.
        unsafe { *dst = c.into_raw() };
    }
    true
}

/// Writes `msg` to `*out_err` (NUL bytes removed) and returns -1.
///
/// # Safety
///
/// Same as [`set_out_ptr`].
unsafe fn set_err(out_err: *mut *mut c_char, msg: String) -> i32 {
    let msg = msg.replace('\0', "");
    // SAFETY: forwarded caller contract; `msg` has no NUL so this cannot fail.
    unsafe { set_out_ptr(out_err, msg) };
    -1
}

/// Hands `value` back through `out`, or reports why it cannot.
///
/// # Safety
///
/// Same as [`set_out_ptr`], for both pointers.
unsafe fn finish(out: *mut *mut c_char, out_err: *mut *mut c_char, value: String) -> i32 {
    // SAFETY: forwarded caller contract.
    if unsafe { set_out_ptr(out, value) } {
        0
    } else {
        // SAFETY: forwarded caller contract.
        unsafe { set_err(out_err, "output contains a NUL byte".to_string()) }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tefas_version() -> *mut c_char {
    // A Cargo version string never contains NUL.
    CString::new(env!("CARGO_PKG_VERSION")).map_or(std::ptr::null_mut(), CString::into_raw)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `ptr` must be a pointer previously returned by this library via
/// `CString::into_raw` and must not have been freed already.
pub unsafe extern "C" fn tefas_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: the caller passes a pointer from `CString::into_raw` exactly once.
    drop(unsafe { CString::from_raw(ptr) });
}

/// Hands a computed result back to C: the value through `out`, or the error
/// message through `out_err`.
///
/// # Safety
///
/// Same as [`set_out_ptr`], for both pointers.
unsafe fn respond(
    out: *mut *mut c_char,
    out_err: *mut *mut c_char,
    result: anyhow::Result<String>,
) -> i32 {
    match result {
        // SAFETY: forwarded caller contract.
        Ok(value) => unsafe { finish(out, out_err, value) },
        // SAFETY: forwarded caller contract.
        Err(e) => unsafe { set_err(out_err, format!("{e:#}")) },
    }
}

fn parse_document_json(html: &str) -> anyhow::Result<String> {
    let (grouped, meta) = tefas::parse_document(html);
    let payload = serde_json::json!({ "data": grouped, "meta": meta });
    serde_json::to_string(&payload).map_err(|e| anyhow::anyhow!("serialize error: {e}"))
}

fn fetch_text_default(url: &str) -> anyhow::Result<String> {
    let cfg = AppConfig::with_defaults();
    let client =
        BlockingClient::new(&cfg).map_err(|e| anyhow::anyhow!("client init error: {e}"))?;
    client
        .fetch_text(url)
        .map_err(|e| anyhow::anyhow!("fetch error: {e}"))
}

fn query_operation_json_default(op_name: &str, payload: Option<&str>) -> anyhow::Result<String> {
    let op = Operation::from_name(op_name)
        .ok_or_else(|| anyhow::anyhow!("unknown operation: {op_name}"))?;
    let payload = match payload {
        None => op.default_payload(),
        Some(raw) => serde_json::from_str::<serde_json::Value>(raw)
            .map_err(|e| anyhow::anyhow!("invalid payload json: {e}"))?,
    };
    let cfg = AppConfig::with_defaults();
    let client =
        BlockingClient::new(&cfg).map_err(|e| anyhow::anyhow!("client init error: {e}"))?;
    let spec = op.spec();
    let url = if spec.endpoint.starts_with("http") {
        spec.endpoint.to_string()
    } else {
        format!("{}{}", cfg.normalized_base_url(), spec.endpoint)
    };
    let resp = client
        .post_json_with_referer(&url, spec.referer, &payload)
        .map_err(|e| anyhow::anyhow!("query error: {e}"))?;
    serde_json::to_string(&resp).map_err(|e| anyhow::anyhow!("serialize error: {e}"))
}

/// Parses a fund page; `*out_json` receives `{"data": ..., "meta": ...}`.
///
/// # Safety
///
/// `html` is null or a valid NUL-terminated string; `out_json` and `out_err`
/// are null or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tefas_parse_document_json(
    html: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> i32 {
    // SAFETY: caller contract above.
    let html = unsafe { c_ptr_to_str(html) };
    // SAFETY: caller contract above.
    unsafe {
        respond(
            out_json,
            out_err,
            html.and_then(|h| parse_document_json(&h)),
        )
    }
}

/// Fetches `url` with the default configuration; `*out_text` receives the body.
///
/// # Safety
///
/// `url` is null or a valid NUL-terminated string; `out_text` and `out_err`
/// are null or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tefas_fetch_text_default(
    url: *const c_char,
    out_text: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> i32 {
    // SAFETY: caller contract above.
    let url = unsafe { c_ptr_to_str(url) };
    // SAFETY: caller contract above.
    unsafe { respond(out_text, out_err, url.and_then(|u| fetch_text_default(&u))) }
}

/// Calls a TEFAS operation by name. A null `payload_json` uses the
/// operation's default payload. `*out_json` receives the response JSON.
///
/// # Safety
///
/// `operation_name` is null or a valid NUL-terminated string; `payload_json`
/// is null or a valid NUL-terminated string; `out_json` and `out_err` are null
/// or valid for writing one pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tefas_query_operation_json_default(
    operation_name: *const c_char,
    payload_json: *const c_char,
    out_json: *mut *mut c_char,
    out_err: *mut *mut c_char,
) -> i32 {
    let result = (|| {
        // SAFETY: caller contract above.
        let op_name = unsafe { c_ptr_to_str(operation_name) }?;
        let payload = if payload_json.is_null() {
            None
        } else {
            // SAFETY: non-null, caller contract above.
            Some(unsafe { c_ptr_to_str(payload_json) }?)
        };
        query_operation_json_default(&op_name, payload.as_deref())
    })();
    // SAFETY: caller contract above.
    unsafe { respond(out_json, out_err, result) }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn take(ptr: *mut c_char) -> String {
        assert!(!ptr.is_null());
        // SAFETY: `ptr` came from this library.
        let s = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_string();
        // SAFETY: freed exactly once.
        unsafe { tefas_free_string(ptr) };
        s
    }

    #[test]
    fn nul_in_output_is_an_error_not_a_panic() {
        let (mut out, mut err) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: both out-pointers are valid locals.
        let rc = unsafe { finish(&mut out, &mut err, "a\0b".to_string()) };
        assert_eq!(rc, -1);
        assert!(out.is_null());
        // SAFETY: set by `finish`.
        assert_eq!(unsafe { take(err) }, "output contains a NUL byte");
    }

    #[test]
    fn parse_and_errors_round_trip() {
        let html = CString::new("<html><body>x</body></html>").unwrap();
        let (mut out, mut err) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: valid input string and out-pointers.
        let rc = unsafe { tefas_parse_document_json(html.as_ptr(), &mut out, &mut err) };
        assert_eq!(rc, 0);
        // SAFETY: set on success.
        assert!(unsafe { take(out) }.starts_with('{'));

        let (mut out, mut err) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: a null input is allowed and reported as an error.
        let rc = unsafe { tefas_parse_document_json(std::ptr::null(), &mut out, &mut err) };
        assert_eq!(rc, -1);
        // SAFETY: set on error.
        assert_eq!(unsafe { take(err) }, "null string pointer");

        let op = CString::new("noSuchOperation").unwrap();
        let (mut out, mut err) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: valid strings and out-pointers.
        let rc = unsafe {
            tefas_query_operation_json_default(op.as_ptr(), std::ptr::null(), &mut out, &mut err)
        };
        assert_eq!(rc, -1);
        // SAFETY: set on error.
        assert!(unsafe { take(err) }.contains("unknown operation"));
    }
}
