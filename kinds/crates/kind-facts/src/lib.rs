//! The facts about a project's code that a kind check needs, in a form that
//! does not depend on the language. A language implementation of
//! [`FactGatherer`] produces them.
//!
//! A package is a unit the language's build tool builds, such as a Cargo
//! package. The facts do not say which module a package belongs to; that is
//! decided by where the project's label files are. A function is any body
//! of code that makes calls; a closure's
//! calls belong to the function that contains it. Each call says where it
//! goes: into project code, into an outside package, or to code the caller
//! was given (an injected dependency, reached through a generic parameter,
//! an interface value or a function value). The facts do not judge whether a
//! call is an effect; that is decided by declarations.
//!
//! The facts also list each body: code written by hand that runs, as
//! opposed to declarations of types, interfaces and constants.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Builds the facts for the project at a root directory.
pub trait FactGatherer {
    fn gather(&self, root: &Path) -> Result<ProjectFacts, GatherError>;
}

/// Failure to obtain facts at all, as opposed to a gap in them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct GatherError {
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectFacts {
    pub packages: BTreeMap<PackageName, Package>,
    /// Every call made from project code, in no particular order.
    pub calls: Vec<Call>,
    /// Comments addressed to the checker, with the code each one covers.
    pub directives: Vec<Directive>,
    /// Every body in project code, in no particular order.
    pub bodies: Vec<Body>,
    /// The version of each outside package the build uses, by the name its
    /// calls give as their package. Several versions are joined with ", ".
    pub outside_versions: BTreeMap<String, String>,
    /// Places where the facts are known to be incomplete.
    pub gaps: Vec<Gap>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageName(pub String);

// sst-allow(logic): A package name prints as its text.
impl std::fmt::Display for PackageName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// The package's directory, relative to the project root, with `/`
    /// between components; empty for the root itself.
    pub dir: String,
    /// The project packages this one declares it depends on.
    pub dependencies: BTreeSet<PackageName>,
}

/// A function in project code. `path` identifies it within its package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionId {
    pub package: PackageName,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub caller: FunctionId,
    /// The caller's name, for people to read.
    pub caller_name: String,
    pub target: CallTarget,
    pub at: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallTarget {
    /// A function in project code, possibly in the caller's own package.
    Project { function: FunctionId, name: String },
    /// An operation in a package outside the project. `path` is the
    /// operation's name from the package root, segments joined by `::`,
    /// with no type arguments.
    External { package: String, path: String },
    /// Code the caller was given rather than chose: a method of a generic
    /// parameter or interface value, or a function value.
    Injected,
    /// A call across a foreign function interface.
    Foreign { path: String },
}

/// Code written by hand that runs: a function, a method, or an
/// implementation of an interface. Declarations of types, interfaces and
/// constants are not bodies, nor is code the language's tools generate from
/// a declaration, such as a derived implementation. Each language says how
/// its code divides into bodies. `name` is for people to read; `at` is
/// where the body starts, such as its signature.
///
/// `logic` lists the places where the body does more than wire, in source
/// order. Wiring is calling functions, building values, binding names,
/// reading fields, taking references and returning. Branches, loops,
/// operators and assignment are logic. Each language says which of its
/// constructs wire, and leaves out code its tools write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    pub package: PackageName,
    pub name: String,
    pub at: Span,
    pub logic: Vec<Span>,
}

/// A comment addressed to the checker. `text` is the comment's content
/// without the language's comment markers. `covers` is the code it applies
/// to, or `None` when it is not placed where it can apply to anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    pub package: PackageName,
    pub text: String,
    pub at: Span,
    pub covers: Option<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub package: Option<PackageName>,
    pub reason: String,
    pub at: Option<Span>,
}

/// A place in a source file. `file` is relative to the project root; `lo`
/// and `hi` are a half-open range of byte offsets; `line` and `column` give
/// the start, counting from 1.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    pub file: String,
    pub lo: usize,
    pub hi: usize,
    pub line: usize,
    pub column: usize,
}

// sst-allow(logic): Waivers and the checker must agree on when one span lies inside another.
impl Span {
    /// Whether `other` lies entirely within this span.
    pub fn contains(&self, other: &Span) -> bool {
        self.file == other.file && self.lo <= other.lo && other.hi <= self.hi
    }
}

// sst-allow(logic): Every report prints a place the same way.
impl std::fmt::Display for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(file: &str, lo: usize, hi: usize) -> Span {
        Span {
            file: file.into(),
            lo,
            hi,
            line: 1,
            column: 1,
        }
    }

    #[test]
    fn a_span_contains_spans_inside_it_in_the_same_file() {
        let outer = span("a.rs", 10, 50);
        assert!(outer.contains(&span("a.rs", 10, 50)));
        assert!(outer.contains(&span("a.rs", 20, 30)));
        assert!(!outer.contains(&span("a.rs", 5, 30)));
        assert!(!outer.contains(&span("a.rs", 20, 51)));
        assert!(!outer.contains(&span("b.rs", 20, 30)));
    }
}
