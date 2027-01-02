//! Python module `mojifolia`. Results are the dictionaries of the JSON output.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use ::mojifolia::{read_document, Engine as Core, Error, Intake, Options};
use mojifolia_desktop::{
    windows_on_screen, Error as DesktopError, Match, Mode, MojifoliaOcr, Rect, Search,
    TextFinder as Finder, TextReader,
};
use pyo3::exceptions::{PyOSError, PyPermissionError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;

fn error(e: Error) -> PyErr {
    let message = e.to_string();
    match e {
        Error::Io { .. } | Error::ModelMissing(_) => PyOSError::new_err(message),
        Error::Inference(_) => PyRuntimeError::new_err(message),
        _ => PyValueError::new_err(message),
    }
}

/// Read without holding the interpreter lock, then hand `write`'s JSON to
/// Python's own parser.
fn read_json<'py>(
    py: Python<'py>,
    engine: Option<&Core>,
    data: &[u8],
    options: &str,
    write: fn(&Intake) -> Result<String, Error>,
) -> PyResult<Bound<'py, PyAny>> {
    let options = Options::from_json(options).map_err(error)?;
    let json = py
        .detach(|| read_document(engine, data, &options).and_then(|d| write(&d)))
        .map_err(error)?;
    py.import("json")?.call_method1("loads", (json,))
}

fn options(language: &str, orient: bool, deskew: bool, tables: bool, review: bool) -> String {
    // The language is checked when the options are parsed.
    let language: String = language
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == '-')
        .collect();
    format!(
        "{{\"language\":\"{language}\",\"orient\":{orient},\"deskew\":{deskew},\
         \"tables\":{tables},\"review\":{review}}}"
    )
}

fn detect_options(orient: bool, max_side: Option<u32>, region: Option<[u32; 4]>) -> Options {
    let mut options = Options::default().with_orientation(orient);
    options.region = region;
    match max_side {
        Some(pixels) => options.with_detection_max_side(pixels),
        None => options,
    }
}

/// Holds the models. Create once and reuse.
#[pyclass(frozen)]
struct Engine(Core);

#[pymethods]
impl Engine {
    #[new]
    fn new(py: Python<'_>, manifest: PathBuf) -> PyResult<Self> {
        py.detach(|| Core::from_manifest(manifest))
            .map(Self)
            .map_err(error)
    }

    /// Read a PNG, JPEG, WebP or PDF given as bytes.
    #[pyo3(signature = (data, *, language="auto", orient=false, deskew=false, tables=false, review=false))]
    #[allow(clippy::too_many_arguments)]
    fn read<'py>(
        &self,
        py: Python<'py>,
        data: &Bound<'py, PyBytes>,
        language: &str,
        orient: bool,
        deskew: bool,
        tables: bool,
        review: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let options = options(language, orient, deskew, tables, review);
        read_json(
            py,
            Some(&self.0),
            data.as_bytes(),
            &options,
            Intake::to_json,
        )
    }

    /// Where the text lines of a PNG, JPEG or WebP are, without reading them.
    #[pyo3(signature = (data, *, orient=false, max_side=None, region=None))]
    fn detect<'py>(
        &self,
        py: Python<'py>,
        data: &Bound<'py, PyBytes>,
        orient: bool,
        max_side: Option<u32>,
        region: Option<[u32; 4]>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let options = detect_options(orient, max_side, region);
        let data = data.as_bytes();
        let json = py
            .detach(|| self.0.detect_bytes(data, &options)?.to_json())
            .map_err(error)?;
        py.import("json")?.call_method1("loads", (json,))
    }

    /// Like `detect` for 8-bit RGB pixels, row major without padding, such as
    /// a screen capture. This skips image encoding and decoding.
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (width, height, rgb, *, orient=false, max_side=None, region=None))]
    fn detect_rgb<'py>(
        &self,
        py: Python<'py>,
        width: u32,
        height: u32,
        rgb: &Bound<'py, PyBytes>,
        orient: bool,
        max_side: Option<u32>,
        region: Option<[u32; 4]>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let options = detect_options(orient, max_side, region);
        let rgb = rgb.as_bytes();
        let json = py
            .detach(|| self.0.detect_rgb(width, height, rgb, &options)?.to_json())
            .map_err(error)?;
        py.import("json")?.call_method1("loads", (json,))
    }

    /// Like `read`, but returns safety data sheet sections.
    #[pyo3(signature = (data, *, language="auto"))]
    fn read_sds<'py>(
        &self,
        py: Python<'py>,
        data: &Bound<'py, PyBytes>,
        language: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let options = options(language, false, false, false, false);
        read_json(py, Some(&self.0), data.as_bytes(), &options, |d| {
            d.sds().to_json()
        })
    }
}

/// Read the text stored in a PDF, without models.
#[pyfunction]
fn read_stored<'py>(py: Python<'py>, data: &Bound<'py, PyBytes>) -> PyResult<Bound<'py, PyAny>> {
    read_json(py, None, data.as_bytes(), "", Intake::to_json)
}

/// Safety data sheet sections of the text stored in a PDF, without models.
#[pyfunction]
fn read_stored_sds<'py>(
    py: Python<'py>,
    data: &Bound<'py, PyBytes>,
) -> PyResult<Bound<'py, PyAny>> {
    read_json(py, None, data.as_bytes(), "", |d| d.sds().to_json())
}

fn desktop_error(e: DesktopError) -> PyErr {
    let message = e.to_string();
    match e {
        DesktopError::AccessDenied(_) => PyPermissionError::new_err(message),
        DesktopError::Invalid(_) => PyValueError::new_err(message),
        _ => PyRuntimeError::new_err(message),
    }
}

/// A value of the desktop search as Python's own lists and dictionaries.
fn to_python<'py>(py: Python<'py>, value: &impl serde::Serialize) -> PyResult<Bound<'py, PyAny>> {
    let json = serde_json::to_string(value).map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    py.import("json")?.call_method1("loads", (json,))
}

fn rect((x, y, width, height): (f64, f64, f64, f64)) -> Rect {
    Rect::new(x, y, width, height)
}

fn search(
    contains: bool,
    mode: &str,
    roi: Option<(f64, f64, f64, f64)>,
    timeout_ms: u64,
    nfkc: bool,
) -> PyResult<Search> {
    Ok(Search {
        matching: if contains {
            Match::Contains
        } else {
            Match::Exact
        },
        mode: match mode {
            "auto" => Mode::Auto,
            "ax" | "uia" => Mode::Ax,
            "ocr" => Mode::Ocr,
            _ => return Err(PyValueError::new_err("mode is auto, ax or ocr")),
        },
        roi: roi.map(rect),
        timeout: Duration::from_millis(timeout_ms),
        nfkc,
        ..Search::default()
    })
}

/// Finds a text in one window of a desktop application (Windows and macOS).
/// Without `manifest` only the accessibility interface is searched.
#[pyclass(frozen)]
struct TextFinder(Mutex<Finder>);

impl TextFinder {
    fn lock(&self) -> PyResult<MutexGuard<'_, Finder>> {
        self.0
            .lock()
            .map_err(|_| PyRuntimeError::new_err("an earlier search crashed"))
    }
}

#[pymethods]
impl TextFinder {
    #[new]
    #[pyo3(signature = (manifest=None, *, window=None, pid=None, detector=None, language="ja"))]
    fn new(
        manifest: Option<PathBuf>,
        window: Option<u64>,
        pid: Option<u32>,
        detector: Option<PathBuf>,
        language: &str,
    ) -> PyResult<Self> {
        let language = language.parse().map_err(PyValueError::new_err)?;
        let reader = manifest.map(|manifest| {
            let mut ocr = MojifoliaOcr::new(manifest);
            if let Some(detector) = detector {
                ocr = ocr.with_detector(detector);
            }
            ocr.language = language;
            Box::new(ocr) as Box<dyn TextReader>
        });
        match window {
            Some(id) => Finder::for_window(id, pid, reader),
            None => Finder::frontmost(reader),
        }
        .map(|finder| Self(Mutex::new(finder)))
        .map_err(desktop_error)
    }

    /// Load the models now instead of at the first search.
    fn prepare_ocr(&self, py: Python<'_>) -> PyResult<()> {
        py.detach(|| self.lock()?.prepare_ocr().map_err(desktop_error))
    }

    /// The first match.
    #[pyo3(signature = (query, *, contains=false, mode="auto", roi=None, timeout_ms=1000, nfkc=false))]
    #[allow(clippy::too_many_arguments)]
    fn find<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        contains: bool,
        mode: &str,
        roi: Option<(f64, f64, f64, f64)>,
        timeout_ms: u64,
        nfkc: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let search = search(contains, mode, roi, timeout_ms, nfkc)?;
        let result = py.detach(|| self.lock()?.find(query, &search).map_err(desktop_error))?;
        to_python(py, &result)
    }

    /// Every match.
    #[pyo3(signature = (query, *, contains=false, mode="auto", roi=None, timeout_ms=1000, nfkc=false))]
    #[allow(clippy::too_many_arguments)]
    fn find_all<'py>(
        &self,
        py: Python<'py>,
        query: &str,
        contains: bool,
        mode: &str,
        roi: Option<(f64, f64, f64, f64)>,
        timeout_ms: u64,
        nfkc: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let search = search(contains, mode, roi, timeout_ms, nfkc)?;
        let result = py.detach(|| self.lock()?.find_all(query, &search).map_err(desktop_error))?;
        to_python(py, &result)
    }

    /// Every match of several queries from one look at the window.
    #[pyo3(signature = (queries, *, contains=false, mode="auto", roi=None, timeout_ms=1000, nfkc=false))]
    #[allow(clippy::too_many_arguments)]
    fn find_many<'py>(
        &self,
        py: Python<'py>,
        queries: Vec<String>,
        contains: bool,
        mode: &str,
        roi: Option<(f64, f64, f64, f64)>,
        timeout_ms: u64,
        nfkc: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let search = search(contains, mode, roi, timeout_ms, nfkc)?;
        let queries: Vec<&str> = queries.iter().map(String::as_str).collect();
        let result = py.detach(|| {
            self.lock()?
                .find_many(&queries, &search)
                .map_err(desktop_error)
        })?;
        to_python(py, &result)
    }

    /// Where text is in the window, without reading it.
    #[pyo3(signature = (*, roi=None))]
    fn detect_regions<'py>(
        &self,
        py: Python<'py>,
        roi: Option<(f64, f64, f64, f64)>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let result = py.detach(|| PyResult::Ok(self.lock()?.detect_regions(roi.map(rect))))?;
        to_python(py, &result)
    }
}

/// The application windows on screen.
#[pyfunction]
fn windows(py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
    let windows = windows_on_screen().map_err(desktop_error)?;
    to_python(py, &windows)
}

#[pymodule]
fn mojifolia(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Engine>()?;
    m.add_class::<TextFinder>()?;
    m.add_function(wrap_pyfunction!(windows, m)?)?;
    m.add_function(wrap_pyfunction!(read_stored, m)?)?;
    m.add_function(wrap_pyfunction!(read_stored_sds, m)?)
}
