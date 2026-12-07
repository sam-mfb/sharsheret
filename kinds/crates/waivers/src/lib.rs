//! The grammar of a waiver: a comment approving code that a module's kind
//! would otherwise forbid. Each language decides how such comments are
//! written and what code each one covers; this crate reads the comment's
//! text, without its comment markers, the same way in every language.
//!
//! ```text
//! sst-allow(effect): Panics only on a broken invariant.
//! ```
//!
//! The text starts with [`MARKER`]. A comment that starts with the marker's
//! prefix `sst-` but is not a well-formed waiver is an error, not ignored,
//! so a misspelled waiver is reported rather than silently doing nothing.

/// What every waiver starts with.
pub const MARKER: &str = "sst-allow";
/// The prefix of every comment addressed to the checker.
pub const PREFIX: &str = "sst-";

/// What a waiver approves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// An effect performed in a module whose kind must not perform one.
    Effect,
    /// Logic in a module whose kind should hold little of it. Recognized
    /// now; checked once contract and composition shapes are.
    Logic,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Rule::Effect => "effect",
            Rule::Logic => "logic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiver {
    pub rule: Rule,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct WaiverError {
    pub message: String,
}

/// Whether comment text is addressed to the checker at all.
pub fn is_directive(text: &str) -> bool {
    text.trim_start().starts_with(PREFIX)
}

/// Reads a directive's text as a waiver.
pub fn parse(text: &str) -> Result<Waiver, WaiverError> {
    let error = |message: &str| WaiverError {
        message: format!("{message}: expected `{MARKER}(<rule>): <reason>`"),
    };
    let rest = text
        .trim()
        .strip_prefix(MARKER)
        .ok_or_else(|| error("not a waiver"))?;
    let rest = rest.strip_prefix('(').ok_or_else(|| error("no rule"))?;
    let (rule, rest) = rest.split_once(')').ok_or_else(|| error("unclosed rule"))?;
    let rule = match rule.trim() {
        "effect" => Rule::Effect,
        "logic" => Rule::Logic,
        other => {
            return Err(WaiverError {
                message: format!("{other:?} is not a rule that can be waived: use effect or logic"),
            });
        }
    };
    let reason = rest
        .strip_prefix(':')
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .ok_or_else(|| error("no reason"))?;
    Ok(Waiver {
        rule,
        reason: reason.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_rule_and_reason() {
        assert_eq!(
            parse(" sst-allow(effect): Panics only on a broken invariant. "),
            Ok(Waiver {
                rule: Rule::Effect,
                reason: "Panics only on a broken invariant.".into()
            })
        );
        assert_eq!(parse("sst-allow( logic ):x").unwrap().rule, Rule::Logic);
    }

    #[test]
    fn recognizes_directives_by_prefix() {
        assert!(is_directive("  sst-allow(effect): x"));
        assert!(is_directive("sst-alow(effect): x"));
        assert!(!is_directive("an ordinary comment"));
    }

    #[test]
    fn refuses_malformed_waivers() {
        for text in [
            "sst-alow(effect): x",
            "sst-allow effect: x",
            "sst-allow(effect x",
            "sst-allow(effect)",
            "sst-allow(effect):   ",
            "sst-allow(effect) x",
            "sst-allow(io): x",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
