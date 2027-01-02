//! C interface of mojifolia. The contract is in `include/mojifolia.h`.

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

use mojifolia::{read_document, Engine, Error, Intake, Options};

const OK: i32 = 0;
const USAGE: i32 = 2;
const INPUT: i32 = 3;
const MODEL: i32 = 4;
const INTERNAL: i32 = 5;

pub struct MojifoliaEngine(Engine);

/// The same groups as the exit codes of the command line tool.
fn status(error: &Error) -> i32 {
    match error {
        Error::InvalidOptions(_) => USAGE,
        Error::ImageDecode(_) | Error::LimitExceeded { .. } | Error::PdfUnsupported => INPUT,
        Error::Manifest(_)
        | Error::ModelMissing(_)
        | Error::ChecksumMismatch(_)
        | Error::UnsupportedModel(_)
        | Error::DictionaryMismatch { .. }
        | Error::LanguageUnsupported(_) => MODEL,
        Error::Io { .. } => INPUT,
        _ => INTERNAL,
    }
}

fn owned(text: impl Into<Vec<u8>>) -> *mut c_char {
    let mut bytes = text.into();
    bytes.retain(|&b| b != 0);
    CString::new(bytes).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Run `body`, storing its error or a panic in `error`. A panic must not cross
/// into C.
unsafe fn guard(error: *mut *mut c_char, body: impl FnOnce() -> Result<(), (i32, String)>) -> i32 {
    if !error.is_null() {
        *error = std::ptr::null_mut();
    }
    let (code, message) = match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(())) => return OK,
        Ok(Err(e)) => e,
        Err(_) => (INTERNAL, "internal error".into()),
    };
    if !error.is_null() {
        *error = owned(message);
    }
    code
}

fn fail(error: Error) -> (i32, String) {
    (status(&error), error.to_string())
}

fn usage(message: &str) -> (i32, String) {
    (USAGE, message.into())
}

unsafe fn text<'a>(pointer: *const c_char) -> Result<&'a str, (i32, String)> {
    if pointer.is_null() {
        return Ok("");
    }
    CStr::from_ptr(pointer)
        .to_str()
        .map_err(|_| usage("string is not UTF-8"))
}

/// # Safety
/// See `mojifolia.h`.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_engine_new(
    manifest_path: *const c_char,
    engine: *mut *mut MojifoliaEngine,
    error: *mut *mut c_char,
) -> i32 {
    guard(error, || {
        if engine.is_null() || manifest_path.is_null() {
            return Err(usage("null argument"));
        }
        *engine = std::ptr::null_mut();
        let loaded = Engine::from_manifest(text(manifest_path)?).map_err(fail)?;
        *engine = Box::into_raw(Box::new(MojifoliaEngine(loaded)));
        Ok(())
    })
}

/// # Safety
/// `engine` came from `mojifolia_engine_new` and is not used again.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_engine_free(engine: *mut MojifoliaEngine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

unsafe fn with_document(
    engine: *const MojifoliaEngine,
    data: *const u8,
    len: usize,
    options: *const c_char,
    out: *mut *mut c_char,
    error: *mut *mut c_char,
    write: impl FnOnce(Intake) -> Result<String, Error>,
) -> i32 {
    guard(error, || {
        if out.is_null() || data.is_null() {
            return Err(usage("null argument"));
        }
        *out = std::ptr::null_mut();
        let options = Options::from_json(text(options)?).map_err(fail)?;
        let bytes = std::slice::from_raw_parts(data, len);
        let engine = engine.as_ref().map(|e| &e.0);
        let json = read_document(engine, bytes, &options)
            .and_then(write)
            .map_err(fail)?;
        *out = owned(json);
        Ok(())
    })
}

/// # Safety
/// See `mojifolia.h`.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_read(
    engine: *const MojifoliaEngine,
    data: *const u8,
    len: usize,
    options_json: *const c_char,
    json: *mut *mut c_char,
    error: *mut *mut c_char,
) -> i32 {
    with_document(engine, data, len, options_json, json, error, |d| {
        d.to_json()
    })
}

/// # Safety
/// See `mojifolia.h`.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_read_sds(
    engine: *const MojifoliaEngine,
    data: *const u8,
    len: usize,
    options_json: *const c_char,
    json: *mut *mut c_char,
    error: *mut *mut c_char,
) -> i32 {
    with_document(engine, data, len, options_json, json, error, |d| {
        d.sds().to_json()
    })
}

/// # Safety
/// See `mojifolia.h`.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_detect(
    engine: *const MojifoliaEngine,
    data: *const u8,
    len: usize,
    options_json: *const c_char,
    json: *mut *mut c_char,
    error: *mut *mut c_char,
) -> i32 {
    guard(error, || {
        let (Some(engine), false, false) = (engine.as_ref(), json.is_null(), data.is_null()) else {
            return Err(usage("null argument"));
        };
        *json = std::ptr::null_mut();
        let options = Options::from_json(text(options_json)?).map_err(fail)?;
        let bytes = std::slice::from_raw_parts(data, len);
        let found = engine.0.detect_bytes(bytes, &options).map_err(fail)?;
        *json = owned(found.to_json().map_err(fail)?);
        Ok(())
    })
}

/// # Safety
/// See `mojifolia.h`.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_detect_rgb(
    engine: *const MojifoliaEngine,
    width: u32,
    height: u32,
    rgb: *const u8,
    len: usize,
    options_json: *const c_char,
    json: *mut *mut c_char,
    error: *mut *mut c_char,
) -> i32 {
    guard(error, || {
        let (Some(engine), false, false) = (engine.as_ref(), json.is_null(), rgb.is_null()) else {
            return Err(usage("null argument"));
        };
        *json = std::ptr::null_mut();
        let options = Options::from_json(text(options_json)?).map_err(fail)?;
        let pixels = std::slice::from_raw_parts(rgb, len);
        let found = engine
            .0
            .detect_rgb(width, height, pixels, &options)
            .map_err(fail)?;
        *json = owned(found.to_json().map_err(fail)?);
        Ok(())
    })
}

/// # Safety
/// `string` came from this library and is not used again.
#[no_mangle]
pub unsafe extern "C" fn mojifolia_string_free(string: *mut c_char) {
    if !string.is_null() {
        drop(CString::from_raw(string));
    }
}
