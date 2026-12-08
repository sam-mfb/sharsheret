# Sample project

A small workspace for trying the kind checker. Some modules follow the rules and some break one on purpose. `expected-report.txt` is the report the checker should give; a test in `crates/kinds` compares them.

| Module | Label | What it shows |
|---|---|---|
| `clock` | contract | A `Clock` trait, and nothing else. Passes. |
| `clock-testing` | logic | A fixed clock for tests. `schedule` takes it as a dev-dependency, which does not count, so `clock` needs no waiver. Passes. |
| `priority` | contract | An enum with derived impls, which are allowed, and a method, which is not: a violation. Sample values for tests sit in `examples.rs`, covered by one waiver on `mod examples;`. Depends on `tally`, a logic module: a violation. Only `alerts` depends on it: a warning. |
| `schedule` | logic | Calls a clock it is given, so it reaches no effect. Calls `mathx`, which nobody declares: a warning. |
| `system-clock` | effect | Reads the system time. Passes. |
| `alerts` | effect | Two packages: `alerts`, and `alert-message` below it with no label of its own. Calls `beacon`, declared as a network effect, and uses `priority`. Passes. The declaration names an older version than the build uses: a warning. |
| `app` | composition | Wires the real clock into the scheduler, which is allowed. Also writes a file itself, and branches in `main`: two violations. A branch in `quiet` is waived. |
| `report` | logic | Prints: a violation. |
| `tally` | logic | Two waived panics, one unwaived. One waiver sits inside a body, one is misspelled and one approves nothing. |
| `stamp` | logic | Depends on `system-clock` and calls it directly instead of taking a `Clock`: two violations. |
| `notes` | none | No label file: a warning that names the kind its code looks like. |

`vendor/` holds two stand-ins for outside packages. They are not workspace members, so the checker treats them as outside code.
