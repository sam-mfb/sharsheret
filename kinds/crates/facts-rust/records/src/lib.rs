//! What the driver records for each compiled crate, and how it is written:
//! one JSON object per line, the crate's unit record first. The driver and
//! the runner both use this crate, so they agree on the format.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};

/// The environment variable naming the directory records are written to.
/// Without it, the driver compiles without recording.
pub const RECORDS_DIR_VAR: &str = "SST_KINDS_RECORDS_DIR";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
pub enum Record {
    Unit(Unit),
    Call(CallRecord),
    Comment(CommentRecord),
    Body(BodyRecord),
    Gap(GapRecord),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub crate_name: String,
    /// The Cargo package, from `CARGO_PKG_NAME`.
    pub package: String,
    /// Whether this compilation is the crate's test harness.
    pub test: bool,
}

/// An item, named as rustc's def path within its crate (stable across
/// crates) and as people read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Def {
    pub crate_name: String,
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dispatch {
    /// A function or inherent method named directly.
    Direct,
    /// A trait method whose implementation the types at the call select.
    SelectedImplementation,
    /// A trait method on a generic parameter or trait object: the
    /// implementation is supplied from outside the function.
    Contract,
    /// A call through a function pointer or other value.
    Indirect,
    /// A function declared in an `extern` block.
    Foreign,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRecord {
    /// The function whose body makes the call; for a closure, the function
    /// that contains it.
    pub owner: Def,
    pub callee: Option<Def>,
    pub dispatch: Dispatch,
    pub span: Span,
}

/// A line comment addressed to the checker, without its `//`. `covers` is
/// the item it is attached to: the next item, when only whitespace,
/// comments and attributes come between.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentRecord {
    pub text: String,
    pub span: Span,
    pub covers: Option<Span>,
}

/// Code written by hand that runs: a free function, an inherent method, a
/// trait's default method, or a trait impl with at least one method, taken
/// as a whole. Derived impls are not recorded. `name` is the item as people
/// read it; `span` is its signature or impl header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyRecord {
    pub name: String,
    pub span: Span,
    /// Where the body does more than wire, in source order.
    pub logic: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapRecord {
    pub reason: String,
    pub span: Option<Span>,
}

/// `file` as rustc names it; `lo`, `hi` byte offsets in the file; `line`
/// and `column` the start, from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub file: String,
    pub lo: usize,
    pub hi: usize,
    pub line: usize,
    pub column: usize,
}

pub fn write_record(out: &mut impl Write, record: &Record) -> std::io::Result<()> {
    serde_json::to_writer(&mut *out, record)?;
    out.write_all(b"\n")
}

pub fn read_records(input: impl BufRead) -> Result<Vec<Record>, String> {
    let mut records = Vec::new();
    for (index, line) in input.lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        records.push(serde_json::from_str(&line).map_err(|e| format!("line {}: {e}", index + 1))?);
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_through_lines() {
        let span = Span {
            file: "src/lib.rs".into(),
            lo: 1,
            hi: 4,
            line: 1,
            column: 2,
        };
        let records = vec![
            Record::Unit(Unit {
                crate_name: "a".into(),
                package: "a".into(),
                test: false,
            }),
            Record::Call(CallRecord {
                owner: Def {
                    crate_name: "a".into(),
                    path: "::f".into(),
                    name: "f".into(),
                },
                callee: None,
                dispatch: Dispatch::Indirect,
                span: span.clone(),
            }),
            Record::Comment(CommentRecord {
                text: "sst-allow(effect): x".into(),
                span: span.clone(),
                covers: None,
            }),
            Record::Body(BodyRecord {
                name: "a::f".into(),
                span: span.clone(),
                logic: vec![span],
            }),
        ];
        let mut out = Vec::new();
        for record in &records {
            write_record(&mut out, record).unwrap();
        }
        assert_eq!(read_records(out.as_slice()).unwrap(), records);
        assert!(
            read_records("{\"record\":\"nope\"}\n".as_bytes())
                .unwrap_err()
                .starts_with("line 1")
        );
    }
}
