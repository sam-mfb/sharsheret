//! The report as text for a terminal.

use crate::{Report, Severity};
use module_label::Kind;
use std::fmt::Write;

impl Report {
    pub fn render(&self) -> String {
        let mut out = String::new();
        let width = self.modules.keys().map(|m| m.0.len()).max().unwrap_or(0);
        out.push_str("Modules\n");
        for (name, m) in &self.modules {
            let declared = m.declared.map(|k| k.name()).unwrap_or("unlabeled");
            let inferred = if m.declared == Some(m.inferred) {
                String::new()
            } else {
                format!("  (code looks like {})", m.inferred)
            };
            // Bodies matter in a contract; bodies with logic in composition.
            let code = match m.declared {
                Some(Kind::Contract) => format!(", code {} (waived {})", m.code, m.code_waived),
                Some(Kind::Composition) => {
                    format!(", logic {} (waived {})", m.logic, m.logic_waived)
                }
                _ => String::new(),
            };
            let _ = writeln!(
                out,
                "  {:width$}  {declared:<11}  performs {}, waived {}, reaches {}, undetermined {}{code}{inferred}",
                name.0, m.performs, m.waived, m.reaches, m.undetermined
            );
            if m.packages.len() > 1 || m.packages.first().is_some_and(|p| p.0 != name.0) {
                let packages: Vec<&str> = m.packages.iter().map(|p| p.0.as_str()).collect();
                let _ = writeln!(out, "  {:width$}  packages: {}", "", packages.join(", "));
            }
        }
        out.push_str("\nFindings\n");
        if self.findings.is_empty() {
            out.push_str("  none\n");
        }
        for f in &self.findings {
            let severity = match f.severity {
                Severity::Violation => "violation",
                Severity::Warning => "warning",
                Severity::Note => "note",
            };
            let subject = f
                .module
                .as_ref()
                .map(|m| format!("{} ", m.0))
                .unwrap_or_default();
            let _ = writeln!(out, "  {severity:<9}  {subject}{} [{}]", f.message, f.rule);
            if let Some(at) = &f.at {
                let more = match f.more {
                    0 => String::new(),
                    1 => " and 1 more place".to_string(),
                    n => format!(" and {n} more places"),
                };
                let _ = writeln!(out, "             at {at}{more}");
            }
        }
        let _ = writeln!(
            out,
            "\n{} violations, {} warnings, {} notes. Declarations: {}",
            self.count(Severity::Violation),
            self.count(Severity::Warning),
            self.count(Severity::Note),
            self.declaration_sources.join(", ")
        );
        out
    }
}
