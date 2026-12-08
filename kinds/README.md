# sst-kinds

A prototype that checks each module of a project against the kind its developer declares: logic, effect, composition or contract. It is kept apart from sharsheret's workspace while the rules settle. Only Rust is supported so far.

## Running it

Rust through `rustup`; the repository's `rust-toolchain.toml` pins the compiler and installs `rustc-dev`, which the driver needs. From this directory:

```sh
cargo run --bin sst-kinds -- sample        # the sample project
cargo run --bin sst-kinds -- .             # the checker itself
```

The first run builds the driver and the project, which takes a few minutes. The program exits with 1 when it finds violations and 2 when it cannot run.

## What a project provides

- **A label for each module.** A module is a directory holding a file named `module.toml`, the same in every language. It states the module's kind (`kind = "logic"`) and, optionally, its concern (`concern = "Works out when the next run is due."`). The concern is for people; nothing checks it yet. Every package at or below that directory belongs to the module, unless a nearer directory has its own label. So a module can span several packages, such as a library and a helper program it builds. A package with no label at or above it is a module of its own, unlabeled. The label may also approve a dependency the rules forbid, with a reason, under `[[allow-dependency]]`, and a contract may say why it has fewer than two dependents with `allow-few-dependents = "<reason>"`.
- **Optionally, the project's Cargo workspaces.** By default the project is the one workspace at its root. A project whose code spans several lists them in `sst-kinds.toml` at its root, under `[[rust.workspace]]`; `allow-unstable = true` checks one with the compiler's unstable features enabled. A member of any listed workspace is project code.
- **Declarations for outside packages.** The analysis does not read outside code, so it is told which outside operations are effects. Declarations for Rust's own crates are shipped in `declarations/rust-std.toml`. A project's `declarations.toml` is laid over them. Each package gets a default (`pure`, `undetermined` or `effect:<category>`) and may classify paths inside it; the longest matching path wins. A package nobody declares is undetermined, never assumed pure. A declaration can name the version it describes, and the check warns when the build uses another.
- **Waivers in the code.** A comment `sst-allow(effect): <reason>` directly before an item approves the effects inside it. `sst-allow(logic): <reason>` approves the bodies inside it in a contract, and the bodies with logic inside it in a composition module. The text inside the comment is the same in every language; how comments are written and which code one covers is each language's concern. In Rust, a waiver is a `//` comment and covers the next item when only whitespace, comments and attributes come between. A waiver before `mod name;` covers the whole module, including a file of its own. A waiver in the wrong place, a misspelled one, or one that approves nothing is reported.

## The rules

An effect is a call to an outside operation declared as an effect, or a foreign call. Calls between packages of one module stay inside it. A module **performs** an effect when its own code makes such a call. It **reaches** an effect when it calls a function in another project module that performs or reaches one. A call through a generic parameter, a trait object or a function value is injected: it reaches nothing, because the effect belongs to whoever supplied the value.

| Declared kind | Must | Must not |
|---|---|---|
| logic | | perform or reach an effect |
| contract | | perform or reach an effect; hold a body |
| composition | | perform an effect; hold a body with logic |
| effect | perform an effect | |

Logic and effect modules must not depend on an effect or composition module. A contract may depend only on other contracts. A contract that fewer than two other modules depend on gets a warning: a contract stands between modules.

A body is code written by hand that runs. In Rust that is a free function, an inherent method, a trait's default method, or a trait impl with at least one method, counted once for the whole impl. Types, traits, method signatures, constants and derived impls are declarations.

A composition module wires: its bodies call functions and methods, build structs, enums, tuples and arrays, bind names with `let`, read fields, take and follow references, write literals, return, and pass closures that do only these. Anything else is logic: `if`, `match`, loops, `let ... else`, operators, indexing, assignment and casts. `?` and `.await` are not logic. Code a macro writes is left out, but code given to a macro counts. A body with logic is one violation, reported at its first place of logic, unless a waiver covers the body. The aim is that composition stays declarative and each exception is written down, so the waivers granted show what logic composition needs.

Test code is not checked: the analysis covers libraries and binaries, so `#[cfg(test)]` code and `tests/` are left out, and dev-dependencies do not count as dependencies. A stand-in that other modules' tests use, such as a fixed clock, belongs in a module of its own that they take as a dev-dependency, not in the contract it implements. When that does not suit, one waiver on its submodule covers it.

A waived effect does not count as performed, so callers do not reach it either. The report also gives the kind the code looks like on its own: effect if it performs an effect, composition if it reaches one or depends on an effect or composition module, contract if it holds no bodies except waived ones, logic otherwise.

## Not yet checked

- Which side of a contract a dependent is on. The check counts dependents; it does not tell a module that implements a contract from one that uses it.
- A contract's outside dependencies. Calls into them are checked like any module's, but depending on an impure outside package is not.
- Tests, examples and build scripts are not analyzed.
- Implicit panics, such as from indexing or overflow, are not calls and are not counted. `std::io` counts as a whole, so writing to an in-memory buffer through `Write` is counted as io.
- A waiver's reason is one comment line.

## Layout

Each module has a `module.toml`, and the checker passes its own check. `sst-kinds.toml` adds the driver's workspace.

| Module | Kind | Concern |
|---|---|---|
| `kind-facts` | contract | The facts about a project's code that a check needs, independent of language |
| `effect-declarations` | logic | Reading and applying declarations of outside effects |
| `module-label` | logic | Reading a module's label file |
| `waivers` | logic | The grammar of a waiver |
| `kind-check` | logic | The rules, and the report |
| `facts-rust` | effect | Gathering the facts for a Rust project. Three packages: the runner; the rustc driver in `driver/`, a separate workspace because it links the compiler; and in `records/`, the format the two share |
| `project-files` | effect | Reading files |
| `console` | effect | Writing to the terminal |
| `kinds` | composition | The `sst-kinds` program |
