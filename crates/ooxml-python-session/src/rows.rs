//! Owns: an application's paged bulk read of a workbook's cells as Python reads it (round 69,
//! PR3): `ooxml_core.RowsStream` (`HostSession.read_rows`), its pages handed out one at a
//! time, each read with the interpreter lock let go, and `ooxml_core.RowsPage`, a page made
//! Python's: typed values as Python's own (a date as `datetime.date`, a time as
//! `datetime.time`, an elapsed time as `datetime.timedelta`), a cell as `xlsx_read` gives it as
//! a dict, straight from the page, no JSON text between; or, for the form `arrow`, the page's
//! values as one pyarrow `RecordBatch` (`crate::rows_arrow`), read from the Arrow IPC stream
//! Rust wrote.
//!
//! Must not: hold logic beyond conversion, or keep a page once it is handed out.

use crate::rows_arrow::ArrowShape;
use ooxml_base::Cancel;
use ooxml_session::CancelToken;
use ooxml_tools::rows::{Counted, PageRows, RowValue, RowsPage, RowsReader};
use ooxml_tools::{compact, ToolError};
use pyo3::exceptions::PyImportError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDate, PyDateTime, PyDelta, PyDict, PyList, PyTime};
use serde_json::Value;
use std::sync::{Arc, Mutex, PoisonError};

/// A tool's refusal, as `HostSession.read_rows` raises it: a `ValueError` whose `args` are
/// `(message, error)`, `error` the refusal's JSON text (what `ooxml_edit`'s `tool_error`
/// reads).
pub(crate) fn rows_error(error: &ToolError) -> PyErr {
    RowsRefused::new_err((error.message().to_owned(), compact(&error.to_json())))
}

pyo3::create_exception!(
    ooxml_core,
    RowsRefused,
    pyo3::exceptions::PyValueError,
    "A bulk read refused: `args` is `(message, error)`, `error` the JSON text of the read \
tool's refusal."
);

/// What `read_rows` with the form `arrow` needs and the module lacks.
const NO_PYARROW: &str =
    "read_rows form='arrow' needs pyarrow: pip install pyarrow (xlsx-agent's extra: pip install 'xlsx-agent[arrow]')";

/// pyarrow's IPC module, or an `ImportError` saying how to install it.
pub(crate) fn pyarrow_ipc(py: Python<'_>) -> PyResult<Bound<'_, PyModule>> {
    py.import("pyarrow.ipc").map_err(|_| PyImportError::new_err(NO_PYARROW))
}

/// The pages of one bulk read (`ooxml_core.RowsStream`), every one of the version the read
/// started on. Threads may share it: each page is handed out once.
#[pyclass(frozen, name = "RowsStream", module = "ooxml_core")]
pub struct PyRowsStream {
    held: Mutex<Held>,
    version: u64,
    /// Ends the page being read, once the stream is closed.
    closed: Arc<CancelToken>,
}

/// A stream's reader, and for the form `arrow` its batches' schema once the first page fixed
/// it.
struct Held {
    reader: Option<Box<dyn RowsReader>>,
    arrow: Option<Option<ArrowShape>>,
}

/// A page read, as it is made Python's.
enum Read {
    Page(RowsPage),
    /// A page whose rows were made an Arrow IPC stream (its own rows let go), and the cells
    /// its batch could not hold.
    Arrow(RowsPage, Vec<u8>, Counted),
}

impl PyRowsStream {
    /// The pages `reader` reads; with `arrow`, each page's values as one record batch.
    pub(crate) fn new(mut reader: Box<dyn RowsReader>, arrow: bool) -> PyRowsStream {
        let version = reader.version();
        let closed = Arc::new(CancelToken::new());
        reader.stopped_by(Arc::clone(&closed) as Arc<dyn Cancel>);
        PyRowsStream {
            held: Mutex::new(Held {
                reader: Some(reader),
                arrow: arrow.then_some(None),
            }),
            version,
            closed,
        }
    }
}

impl Held {
    fn next(&mut self) -> Option<Result<Read, ToolError>> {
        let next = self.reader.as_mut()?.next_page();
        let read = match (next, &mut self.arrow) {
            (Some(Ok(mut page)), Some(shape)) => {
                let shape = shape.get_or_insert_with(|| ArrowShape::of(&page));
                shape.batch(&page).map(|(bytes, unfit)| {
                    page.rows = PageRows::Values(Vec::new());
                    Read::Arrow(page, bytes, unfit)
                })
            }
            (Some(Ok(page)), None) => Ok(Read::Page(page)),
            (Some(Err(error)), _) => Err(error),
            (None, _) => {
                self.reader = None;
                return None;
            }
        };
        if read.is_err() {
            self.reader = None;
        }
        Some(read)
    }
}

#[pymethods]
impl PyRowsStream {
    /// The version every page reads.
    #[getter]
    fn version(&self) -> u64 {
        self.version
    }

    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__(&self, py: Python<'_>) -> PyResult<Option<PyRowsPage>> {
        let next = py.detach(|| self.held.lock().unwrap_or_else(PoisonError::into_inner).next());
        match next {
            None => Ok(None),
            Some(Ok(Read::Page(page))) => page_of(py, page, None).map(Some),
            Some(Ok(Read::Arrow(page, bytes, unfit))) => {
                let stream = pyarrow_ipc(py)?.call_method1("open_stream", (PyBytes::new(py, &bytes),))?;
                drop(bytes);
                let batch = stream.call_method0("read_next_batch")?;
                page_of(py, page, Some((batch, unfit))).map(Some)
            }
            Some(Err(_)) if self.closed.is_cancelled() => Ok(None),
            Some(Err(error)) => Err(rows_error(&error)),
        }
    }

    /// Let the read go: no page follows, and one being read in another thread ends.
    fn close(&self, py: Python<'_>) {
        self.closed.cancel();
        py.detach(|| self.held.lock().unwrap_or_else(PoisonError::into_inner).reader = None);
    }
}

/// One page of a bulk read (`ooxml_core.RowsPage`).
#[pyclass(frozen, name = "RowsPage", module = "ooxml_core", get_all)]
pub struct PyRowsPage {
    /// Its first row's position in the target, from 1.
    first_row: usize,
    /// The target's columns: a table's names, else the sheet's column letters.
    columns: Vec<String>,
    /// The rows: each a list of values (`values`) or of `xlsx_read`'s cells (`cells`); for
    /// `arrow`, one pyarrow `RecordBatch`.
    rows: Py<PyAny>,
    /// Each row's formulas' texts (`None` where a cell has none, or its text is withheld);
    /// `None` unless asked for.
    formulas: Option<Py<PyList>>,
    /// The version read.
    version: u64,
    /// What the read says (once, on the page it concerns).
    warnings: Vec<String>,
    /// What the page did not give: `{"withheld": {count, first}}` (cells withheld from the
    /// model, given as None), `{"formula_withheld": ...}` (formulas whose text is withheld),
    /// `{"unfit": ...}` (`arrow`: values the column's type, fixed by the first page, cannot hold,
    /// given null, with `way_out`); `None` where it gave everything.
    cut: Option<Py<PyDict>>,
    /// `{count, first}`: the formula cells given a calculated value; `None` where there are none.
    calculated: Option<Py<PyDict>>,
    /// Why others have no calculated value, as `xlsx_read` says it: a list of `{reason, name, at,
    /// count, old_values}`; `None` where there are none. The cells no entry counts are in
    /// `cut["not_calculated"]`.
    not_calculated: Option<Py<PyAny>>,
    /// `cells`: the page's data as `xlsx_read` gives it, its rows' place None; `None` for
    /// `values`.
    data: Option<Py<PyDict>>,
    /// `xlsx_read`'s cursor at the next page's first row; `None` on the last page.
    next_cursor: Option<String>,
}

#[pymethods]
impl PyRowsPage {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.rows.bind(py).len()
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "RowsPage(first_row={}, rows={}, version={})",
            self.first_row,
            self.rows.bind(py).len()?,
            self.version
        ))
    }
}

/// `page` made Python's; `arrow`: its rows' batch, and the cells the batch could not hold.
fn page_of<'py>(py: Python<'py>, page: RowsPage, arrow: Option<(Bound<'py, PyAny>, Counted)>) -> PyResult<PyRowsPage> {
    let (rows, unfit) = match (arrow, page.rows) {
        (Some((batch, unfit)), _) => (batch, unfit),
        (None, PageRows::Values(rows)) => (
            rows_list(py, rows, |py, v| value_of(py, v))?.into_any(),
            Counted::default(),
        ),
        (None, PageRows::Cells(rows)) => (
            rows_list(py, rows, |py, v| json_of(py, &v))?.into_any(),
            Counted::default(),
        ),
    };
    let formulas = page
        .formulas
        .map(|rows| rows_list(py, rows, |py, f| Ok(f.into_pyobject(py)?.into_any())))
        .transpose()?;
    let cut = PyDict::new(py);
    for (key, counted) in [
        ("withheld", &page.withheld),
        ("formula_withheld", &page.formula_withheld),
    ] {
        if counted.count > 0 {
            cut.set_item(key, counted_of(py, counted)?)?;
        }
    }
    if unfit.count > 0 {
        let counted = counted_of(py, &unfit)?;
        counted.set_item("way_out", "read_rows(form='values') gives each value as it is")?;
        cut.set_item("unfit", counted)?;
    }
    if page.more_not_calculated > 0 {
        let more = PyDict::new(py);
        more.set_item("count", page.more_not_calculated)?;
        cut.set_item("not_calculated", more)?;
    }
    let calculated = (page.calculated.count > 0)
        .then(|| counted_of(py, &page.calculated))
        .transpose()?;
    let not_calculated = (!page.not_calculated.is_empty())
        .then(|| json_of(py, &Value::Array(page.not_calculated)))
        .transpose()?;
    let data = match page.data {
        Some(data) => Some(json_of(py, &Value::Object(data))?.cast_into::<PyDict>()?.unbind()),
        None => None,
    };
    Ok(PyRowsPage {
        first_row: page.first_row,
        columns: page.columns,
        rows: rows.unbind(),
        formulas: formulas.map(Bound::unbind),
        version: page.version,
        warnings: page.warnings,
        cut: (!cut.is_empty()).then(|| cut.unbind()),
        calculated: calculated.map(Bound::unbind),
        not_calculated: not_calculated.map(Bound::unbind),
        data,
        next_cursor: page.next_cursor,
    })
}

/// `rows` as a list of lists, each item made by `item` (and dropped as it is made).
pub(crate) fn rows_list<'py, T>(
    py: Python<'py>,
    rows: Vec<Vec<T>>,
    item: impl Fn(Python<'py>, T) -> PyResult<Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyList>> {
    let out = PyList::empty(py);
    for row in rows {
        let cells = PyList::empty(py);
        for cell in row {
            cells.append(item(py, cell)?)?;
        }
        out.append(cells)?;
    }
    Ok(out)
}

fn counted_of<'py>(py: Python<'py>, counted: &Counted) -> PyResult<Bound<'py, PyDict>> {
    let out = PyDict::new(py);
    out.set_item("count", counted.count)?;
    out.set_item("first", &counted.first)?;
    Ok(out)
}

/// A typed value as Python's own.
fn value_of(py: Python<'_>, value: RowValue) -> PyResult<Bound<'_, PyAny>> {
    Ok(match value {
        RowValue::Blank => py.None().into_bound(py),
        RowValue::Bool(b) => b.into_pyobject(py)?.to_owned().into_any(),
        RowValue::Int(n) => n.into_pyobject(py)?.into_any(),
        RowValue::Float(f) => f.into_pyobject(py)?.into_any(),
        RowValue::Text(text) | RowValue::Error(text) => text.into_pyobject(py)?.into_any(),
        RowValue::Date(d) => PyDate::new(py, d.year, d.month, d.day)?.into_any(),
        RowValue::DateTime(d, c) => PyDateTime::new(
            py,
            d.year,
            d.month,
            d.day,
            c.hour,
            c.minute,
            c.second,
            u32::from(c.milli) * 1000,
            None,
        )?
        .into_any(),
        RowValue::Time(c) => PyTime::new(py, c.hour, c.minute, c.second, u32::from(c.milli) * 1000, None)?.into_any(),
        RowValue::Duration(ms) => {
            let (seconds, milli) = (ms.div_euclid(1000), ms.rem_euclid(1000));
            let (days, seconds) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
            let days = i32::try_from(days).unwrap_or(i32::MAX);
            let seconds = i32::try_from(seconds).unwrap_or(0);
            let micro = i32::try_from(milli * 1000).unwrap_or(0);
            PyDelta::new(py, days, seconds, micro, false)?.into_any()
        }
        RowValue::List(items) => PyList::new(py, items)?.into_any(),
    })
}

/// A JSON value as `json.loads` gives it.
pub(crate) fn json_of<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    Ok(match value {
        Value::Null => py.None().into_bound(py),
        Value::Bool(b) => b.into_pyobject(py)?.to_owned().into_any(),
        Value::Number(n) => match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => i.into_pyobject(py)?.into_any(),
            (None, Some(u)) => u.into_pyobject(py)?.into_any(),
            (None, None) => n.as_f64().unwrap_or(f64::NAN).into_pyobject(py)?.into_any(),
        },
        Value::String(text) => text.into_pyobject(py)?.into_any(),
        Value::Array(items) => {
            let out = PyList::empty(py);
            for item in items {
                out.append(json_of(py, item)?)?;
            }
            out.into_any()
        }
        Value::Object(map) => {
            let out = PyDict::new(py);
            for (key, item) in map {
                out.set_item(key, json_of(py, item)?)?;
            }
            out.into_any()
        }
    })
}
