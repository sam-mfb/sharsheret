//! The `sst` program. It composes the other crates and owns no analysis,
//! judgment or presentation of its own.
//!
//! `sst map` builds the graph for a selected build with the language's
//! grapher, evaluates it with the selected evaluator, builds the map, saves
//! it with map-persist, and shows it: written as a page, served to a
//! browser, or both. `sst draft` checks, renders or previews a draft laid
//! over its saved base map.
//!
//! `sst eval` runs the manual evaluator's answer commands on a workbook that
//! `sst map --evaluator manual` wrote.
//!
//! - [`run`] runs `sst map` against injected implementations and outputs.
//! - [`eval`] runs `sst eval`.
//! - [`draft`] runs `sst draft`: checks, renders or previews a draft.
//! - [`show`] runs `sst show`: reopens a saved map and shows its page.
//! - [`implementations`] names the graphers and evaluators a command can
//!   select, and the contract for supplying them.
//! - [`serve`] serves one page over HTTP.
//! - [`cli`] turns command-line arguments into commands.

pub mod cli;
pub mod draft;
pub mod eval;
pub mod implementations;
pub mod run;
pub mod serve;
pub mod show;
