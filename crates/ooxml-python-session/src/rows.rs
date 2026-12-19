//! Owns: an application's paged bulk read of a workbook's cells as Python reads it (round 69,
//! PR3): `ooxml_core.RowsStream` (`HostSession.read_rows`), its pages handed out one at a
//! time, each read with the interpreter lock let go, and `ooxml_core.RowsPage`, a page made
//! Python's: typed values as Python's own (a date as `datetime.date`, a time as
//! `datetime.time`, an elapsed time as `datetime.timedelta`), a cell as `xlsx_read` gives it as
//! a dict, straight from the page, no JSON text between.
//!
//! Must not: hold logic beyond conversion, or keep a page once it is handed out.

use ooxml_tools::rows::{Counted, PageRows, RowValue, RowsPage, RowsReader};
use ooxml_tools::{compact, ToolError};
use pyo3::prelude::*;
use pyo3::types::{PyDate, PyDateTime, PyDelta, PyDict, PyList, PyTime};
use serde_json::Value;
use std::sync::{Mutex, PoisonError};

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

/// The pages of one bulk read (`ooxml_core.RowsStream`), every one of the version the read
/// started on. Threads may share it: each page is handed out once.
#[pyclass(frozen, name = "RowsStream", module = "ooxml_core")]
pub struct PyRowsStream {
    reader: Mutex<Option<Box<dyn RowsReader>>>,
    version: u64,
}

impl PyRowsStream {
    pub(crate) fn new(reader: Box<dyn RowsReader>) -> PyRowsStream {
        let version = reader.version();
        PyRowsStream {
            reader: Mutex::new(Some(reader)),
            version,
        }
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
        let next = py.detach(|| {
            let mut held = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
            let next = held.as_mut()?.next_page();
            if !matches!(next, Some(Ok(_))) {
                *held = None;
            }
            next
        });
        match next {
            None => Ok(None),
            Some(Ok(page)) => page_of(py, page).map(Some),
            Some(Err(error)) => Err(rows_error(&error)),
        }
    }

    /// Let the read go: no page follows.
    fn close(&self) {
        *self.reader.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// One page of a bulk read (`ooxml_core.RowsPage`).
#[pyclass(frozen, name = "RowsPage", module = "ooxml_core", get_all)]
pub struct PyRowsPage {
    /// Its first row's position in the target, from 1.
    first_row: usize,
    /// The target's columns: a table's names, else the sheet's column letters.
    columns: Vec<String>,
    /// The rows: each a list of values (`values`) or of `xlsx_read`'s cells (`cells`).
    rows: Py<PyList>,
    /// Each row's formulas' texts (`None` where a cell has none, or its text is withheld);
    /// `None` unless asked for.
    formulas: Option<Py<PyList>>,
    /// The version read.
    version: u64,
    /// What the read says (once, on the page it concerns).
    warnings: Vec<String>,
    /// What the page did not give: `{"withheld": {count, first}}` (cells withheld from the
    /// model, given as None), `{"formula_withheld": ...}` (formulas whose text is withheld);
    /// `None` where it gave everything.
    cut: Option<Py<PyDict>>,
    /// `cells`: the page's data as `xlsx_read` gives it, its rows' place None; `None` for
    /// `values`.
    data: Option<Py<PyDict>>,
    /// `xlsx_read`'s cursor at the next page's first row; `None` on the last page.
    next_cursor: Option<String>,
}

#[pymethods]
impl PyRowsPage {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.rows.bind(py).len()
    }

    fn __repr__(&self, py: Python<'_>) -> String {
        format!(
            "RowsPage(first_row={}, rows={}, version={})",
            self.first_row,
            self.rows.bind(py).len(),
            self.version
        )
    }
}

fn page_of(py: Python<'_>, page: RowsPage) -> PyResult<PyRowsPage> {
    let rows = match page.rows {
        PageRows::Values(rows) => rows_list(py, rows, |py, v| value_of(py, v))?,
        PageRows::Cells(rows) => rows_list(py, rows, |py, v| json_of(py, &v))?,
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
