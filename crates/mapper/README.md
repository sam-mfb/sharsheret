# mapper: the `sst` program

`sst map` analyzes one build of a project, has it evaluated, and saves and shows the resulting map. `sst show` shows a saved map again. `sst eval` is how a person or an agent answers the manual evaluator's questions.

## `sst map`

```sh
sst map <root> --language <rust|typescript> [--cache <dir>] [--exclude <list>] \
    --target <target> [--target <target> ...] --configuration <settings> \
    --evaluator <manual|llm> [--workbook <dir>] [--agent <none|wait|claude>] \
    [--reuse-answers <old workbook>] [--layers <list> | --draft <draft.toml>] \
    --out <map.toml> [--page <map.html>] [--serve <address>]
```

| Option | Meaning |
| --- | --- |
| `<root>` | The directory holding the project's source. |
| `--language` | Selects the grapher: project-graph-rust or project-graph-typescript. |
| `--cache` | For Rust: where the grapher keeps its rustc driver and build output between runs. Without it, `<root>/target/sst`. The first run builds the driver, which takes about a minute. |
| `--exclude` | Outside crates or packages whose routes the graph leaves out, separated by commas. It replaces the default list. For Rust the default is `std`, `core`, `alloc`, `thiserror`, `futures`, `serde`, `serde_json`, `tokio` and `tokio-util`: the toolchain and the crates that shape the language in our Rust principles. For TypeScript it is empty. `--exclude ''` keeps every route. The graph and the map's page record the list and how many routes and facts it removed, as a coverage gap. |
| `--target`, `--configuration` | The build to analyze, in the grapher's terms. For Rust, the target is a package, optionally with one target as `package/bin:name`, and the configuration is `default features` or Cargo flags such as `--features x`. For TypeScript, the target is the tsconfig file, relative to the root, and the configuration is `tsconfig`. `--target` can be given more than once; `sst map` joins the values with commas into one target, as in `--target kkt --target kkt-keymode`, which is the same as `--target kkt,kkt-keymode`. The Rust grapher reads that as several packages built together; see below. The TypeScript grapher refuses it. |
| `--evaluator` | Who judges the graph. `manual` needs `--workbook`. `llm` asks Claude and needs `ANTHROPIC_API_KEY`; without it, `sst map` stops before analysis. |
| `--agent` | For `manual`: who answers while `sst map` runs. `none` (the default when the option is left out) stops after writing the workbook. `wait` shows the request and checks every 5 seconds for a submission, for up to 4 hours. `claude` runs Claude Code in the project directory; `sst` must be on `PATH` for it to run `sst eval`. |
| `--reuse-answers` | For `manual`: an older workbook directory to copy still-valid answers from when starting a fresh `--workbook`. The old workbook is read-only. Each old answer whose citations (routes, facts, modules, pieces) still resolve and that passes the normal checks is copied; stale or failing answers are dropped and reported with their reasons, and anything left unanswered is left for the agent. When the graph is unchanged and every answer from a submitted workbook is reused, the new workbook is submitted automatically with no agent run. |
| `--layers` | Fixes the map's layers in advance, from top to bottom, separated by commas. The first layer holds the program, which uses the others, and the last the foundations. The evaluator then names one of these layers for each module it judges, and defers, with a reason, a module that fits none. Without `--layers` or `--draft`, the evaluator proposes the layers. |
| `--draft` | Fixes the layers from a draft laid over its base map: the combined map's layers, top to bottom. Each module's layer in the combined map is shown to the evaluator as a hint, not a rule. A draft with problems stops `sst map` before analysis. Cannot be given with `--layers`. |
| `--out` | Where to save the map. map-persist writes it, and it can be reopened without analysis. |
| `--page` | Also write the map-web page to this file. |
| `--serve` | Also serve the page at this address, such as `127.0.0.1:8080`, until stopped. |

Problems the map builder finds while joining the evaluation to the graph are printed as notes. The map is built without them.

### Several Rust programs in one map

A Rust workspace with several programs can be mapped in one run by naming each program's package, such as `--target kkt --target kkt-keymode`. Each must be a bare package name. The grapher runs one `cargo check -p kkt -p kkt-keymode`, so a crate that several programs use is one module on the map, built once. The configuration applies to every package; Cargo's `package/feature` form, as in `--features kkt/tls`, gives a feature to one of them. Cargo builds a shared crate with every feature any of the selected packages enables. So the map describes the programs built together, which can differ from each program built alone. Each build unit records the features it was built with. The map's target reads `kkt,kkt-keymode`, and its project is the workspace directory's name.

A workspace package that none of the selected targets reaches is not a module. The map's gaps list names it and says that the build of the selected targets does not reach it. To include it, add a target that uses it.

There is no option to map the whole workspace. Naming the programs records which ones the map describes. A whole-workspace build would also take in scratch and test-only crates as if they were part of the architecture.

## `sst show`

```sh
sst show <map.toml> [--page <map.html>] [--serve <address>]
```

Reopens a map saved by `sst map --out`, without analysis or evaluation, and writes or serves its page. For example, the checked-in map of sharsheret: `sst show docs/architecture/sharsheret-map.toml --serve 127.0.0.1:8080`.

## The LLM evaluator

`--evaluator llm` sends each module piece, the clusters and each page of routes to Claude (graph-evaluator-llm's recommended model and settings) with excerpts of the cited source, at most 40 lines each. A request may take up to 10 minutes, and one that fails for a passing reason is retried after 2, 8 and 30 seconds. Progress goes to standard error. Answers the evaluator's checks refuse go back to the model for repair; if they still fail, `sst map` stops and names the piece.

## The manual evaluator and `sst eval`

The manual evaluator writes a workbook into the `--workbook` directory: instructions, one readable piece per module and per pair of modules, and the answers so far. Someone answers it with `sst eval` and finishes with `sst eval ... submit`. With `--agent wait` or `--agent claude`, one `sst map` run waits for that and then builds the map. With `--agent none`, `sst map` stops after writing the workbook, with a message that the answers are not submitted. Run the same command again after they are: it resumes the workbook and builds the map. A run that stops without a submission keeps the answers recorded so far.

```sh
sst eval --workbook <dir> help        # the answer commands
sst eval --workbook <dir> index       # the pieces and how far each has got
sst eval --workbook <dir> show module/<name>
sst eval --workbook <dir> judge module:<name> --concern ... --kind ... --cluster ... --reason ... --cite ...
sst eval --workbook <dir> submit
```

`sst eval` exits with 0 when the command did its work, 1 when an answer was refused or a check found problems (the output says why), and 2 when the command could not run.

## Example: sharsheret itself

The Rust grapher needs the pinned toolchain from `rust-toolchain.toml`, with its `rustc-dev` component. From the repository root:

```sh
cargo build -p mapper
target/debug/sst map . --language rust --target mapper --configuration "default features" \
    --evaluator manual --workbook target/sst-self/workbook --agent claude \
    --out target/sst-self/map.toml --page target/sst-self/map.html
```

The `mapper` package depends on every other crate, so its build covers the whole project. The default `--exclude` list applies, so routes from `std`, `serde`, `tokio` and the other crates that shape the language are left out. With `--agent claude`, Claude Code answers the workbook. With `--agent none`, answer it yourself with `sst eval` and run the command again. `tests/sharsheret_rust.rs` runs the same steps for the smaller `map-builder` package, with a few answers.

`docs/architecture/sharsheret-map.toml` is the saved result of this command with `--agent claude` and `target/debug` on `PATH`, run on commit ef4242d with the default `--exclude` list; the map records the commit and the list in its `[source]` table. That run fixed no layers, so Claude Code proposed them, top to bottom: program, evaluation, maps, graphers and foundations. It judged all 17 modules, recorded the relationships between modules, and set aside the routine routes, such as clap builder calls and derived code. One answer was then revised with `sst eval`. Two routes in `mapper` stop before the origin of the grapher and evaluator that `run::build` calls, so they are labeled as direct use of the contracts, not as injection: the trace does not show the handoff. The routes where `Installed` constructs the implementations are labeled as wiring. To look at it without analysis:

```sh
target/debug/sst show docs/architecture/sharsheret-map.toml --serve 127.0.0.1:8080
```

To refresh it after the code changes, run the command above again with `--draft docs/architecture/sharsheret.toml`, `--out docs/architecture/sharsheret-map.toml` and an empty workbook directory. `--draft` takes the layers from the draft laid over the current map, so every refresh keeps the same layer order and shows each module's earlier layer as a hint:

```sh
target/debug/sst map . --language rust --target mapper --configuration "default features" \
    --evaluator manual --workbook target/sst-self/workbook --agent claude \
    --draft docs/architecture/sharsheret.toml \
    --out docs/architecture/sharsheret-map.toml --page target/sst-self/map.html
```

A workbook for an older commit is refused rather than overwritten, since its answers cite another graph. To carry answers forward on a new commit, point `--workbook` at a fresh directory and pass `--reuse-answers <old workbook>`: `sst map` reads the old workbook without modifying it, copies every answer whose citations still resolve and that passes the checks, reports how many were copied and dropped with reasons, and skips the agent when nothing changed. A workbook made with other fixed layers, or with none when this run fixes them, is also refused rather than resumed: start a fresh workbook directory (with `--reuse-answers` to keep answers whose layers still fit). `tests/checked_in_map.rs` checks that the checked-in map still loads, fits together and renders with `sst show`, so a change to the saved format or the map's rules that breaks it fails the tests.

## Example: the TypeScript sample

`sst` runs the TypeScript collector from the checkout it was built from, so run `npm ci` in that checkout's `crates/project-graph-typescript/collector` first, even for an `sst` copied elsewhere. The collector needs Node 22.18 or later.

```sh
cargo build -p mapper
sst=target/debug/sst
$sst map crates/project-graph-typescript/sample --language typescript --target tsconfig.json \
    --configuration tsconfig --evaluator manual --workbook /tmp/sst-sample/workbook \
    --out /tmp/sst-sample/map.toml --page /tmp/sst-sample/map.html
# answer with: $sst eval --workbook /tmp/sst-sample/workbook ...; then submit
# and run the same sst map command again
```

`tests/typescript_manual.rs` runs these steps with a few answers and checks the saved map, both as two runs and as one run with `--agent wait`.

## Routes set aside during evaluation

`sst eval skip-route route:<id> --reason "Only the declared dependency remains."`
records a considered route that carries no relationship. `sst eval skip-rest <piece>
--reason "Routine helper calls."` applies one reason to the remaining routes in a piece.
To undo a set-aside made by mistake, run `sst eval reopen route:<id>` for one route,
`sst eval reopen <piece> --reason "Routine helper calls."` for every route in a piece
sharing that reason, or `sst eval reopen <piece>` for every set-aside route in a piece.
Route commands (`show`, `skip-route`, `reopen`, and `--cite`) accept either the
workbook handle (`route:<id>`) or the route identifier shown in `map.toml` (for
example `route:8151` when the workbook handle is `route:route:8151`).
Both the manual and LLM evaluators preserve these reasons in the map as deferred
route reviews. Routes nobody considered remain unreviewed. The page calls deferred
routes “set aside”, counts them separately from unreviewed routes, and folds routes
sharing one reason into a group. Expanding a group reveals each route and its evidence.

A route should not be both cited by a relationship and set aside. If both answers
are recorded, the relationship wins when building the map. Setting aside a route
does not review its hops or the dependencies it travels along. Saved maps use the
existing deferred review format and need no format migration. Previously saved
maps that lost these reasons must be rebuilt from their evaluator workbook.
