//! Python module `mojifolia`. Results are the dictionaries of the JSON output.

use std::path::PathBuf;

use ::mojifolia::{read_document, Engine as Core, Error, Intake, Options, Point, Quad};
use pyo3::exceptions::{PyOSError, PyRuntimeError, PyValueError};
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

    /// Read only the lines in `quads`, which `detect_rgb` found on the same
    /// pixels, and return the page dictionary of them. Reading a few lines at a
    /// time lets a search stop early.
    #[pyo3(signature = (width, height, rgb, quads, *, language="auto"))]
    fn read_regions<'py>(
        &self,
        py: Python<'py>,
        width: u32,
        height: u32,
        rgb: &Bound<'py, PyBytes>,
        quads: Vec<[(f64, f64); 4]>,
        language: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let language = language.parse().map_err(PyValueError::new_err)?;
        let options = Options::default().with_language(language);
        let quads = quads
            .into_iter()
            .map(|q| Quad(q.map(|(x, y)| Point { x, y })))
            .collect();
        let rgb = rgb.as_bytes();
        let json = py
            .detach(|| {
                let lines = self.0.read_lines(width, height, rgb, quads, &options)?;
                self.0
                    .assemble(width, height, rgb, lines, &options)?
                    .to_json()
            })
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

#[pymodule]
fn mojifolia(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Engine>()?;
    m.add_function(wrap_pyfunction!(read_stored, m)?)?;
    m.add_function(wrap_pyfunction!(read_stored_sds, m)?)
}
