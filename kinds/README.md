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

- **A label for each module.** A file named `module.toml` in the module's directory, the same in every language: `kind = "logic"`. It may also approve a dependency the rules forbid, with a reason, under `[[allow-dependency]]`.
- **Declarations for outside packages.** The analysis does not read outside code, so it is told which outside operations are effects. Declarations for Rust's own crates are shipped in `declarations/rust-std.toml`. A project's `declarations.toml` is laid over them. Each package gets a default (`pure`, `undetermined` or `effect:<category>`) and may classify paths inside it; the longest matching path wins. A package nobody declares is undetermined, never assumed pure. A declaration can name the version it describes, and the check warns when the build uses another.
- **Waivers in the code.** A comment `sst-allow(effect): <reason>` directly before an item approves the effects inside it. The text inside the comment is the same in every language; how comments are written and which code one covers is each language's concern. In Rust, a waiver is a `//` comment and covers the next item when only whitespace, comments and attributes come between. A waiver in the wrong place, a misspelled one, or one that approves nothing is reported.

## The rules

An effect is a call to an outside operation declared as an effect, or a foreign call. A module **performs** an effect when its own code makes such a call. It **reaches** an effect when it calls a function in another project module that performs or reaches one. A call through a generic parameter, a trait object or a function value is injected: it reaches nothing, because the effect belongs to whoever supplied the value.

| Declared kind | Must | Must not |
|---|---|---|
| logic | | perform or reach an effect |
| contract | | perform or reach an effect |
| composition | | perform an effect |
| effect | perform an effect | |

Every kind but composition must not depend on an effect or composition module.

A waived effect does not count as performed, so callers do not reach it either. The report also gives the kind the code looks like on its own: effect if it performs an effect, composition if it reaches one or depends on an effect or composition module, logic otherwise.

## Not yet checked

- Contract and composition shape: what a contract module may contain, and that a composition module mostly wires. Contracts are not yet told apart from logic.
- `logic` waivers are read but approve nothing yet.
- Tests, examples and build scripts are not analyzed.
- Implicit panics, such as from indexing or overflow, are not calls and are not counted. `std::io` counts as a whole, so writing to an in-memory buffer through `Write` is counted as io.
- A waiver's reason is one comment line.

## Layout

Each crate has a `module.toml`, and the checker passes its own check.

| Crate | Kind | Concern |
|---|---|---|
| `kind-facts` | contract | The facts about a project's code that a check needs, independent of language |
| `effect-declarations` | logic | Reading and applying declarations of outside effects |
| `module-label` | logic | Reading a module's label file |
| `waivers` | logic | The grammar of a waiver |
| `kind-check` | logic | The rules, and the report |
| `facts-rust` | effect | Gathering the facts for a Cargo workspace, through a rustc driver in `driver/` |
| `facts-rust/records` | contract | The records the driver writes |
| `project-files` | effect | Reading files |
| `console` | effect | Writing to the terminal |
| `kinds` | composition | The `sst-kinds` program |
