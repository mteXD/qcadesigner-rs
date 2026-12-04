# Validation roadmap

## Completed: bistable numerical regression (2026-11-12)

- Read the repository requirements, Rust implementation and upstream C parser/engine.
- Built a headless executable using the upstream file/options parser, object model,
  simulation helpers and bistable engine with GLib/GObject; no GTK runtime required.
- Preserved upstream sources and all historical root CSVs. Exact checked replacements
  operate only on generated C copies: guard the initial shuffle in both modes;
  accumulate convergence only in the separately named corrected mode.
- Added wire, inverter, majority and existing demux fixtures, eight actual C result
  files, source/circuit/options/result hashes, stable serialized-ID mappings and
  recorded toolchain provenance. Regeneration and checks are automated.
- Added strict reusable numeric CSV parsing/comparison, separate input/clock/settled/
  full-output categories, configurable absolute/relative tolerances, actionable
  diagnostics and negative tests. No resampling or alignment heuristics.
- Verified all eight deterministic C/Rust cases, repeated C processes and seed
  independence. Matching maximum polarization error < 1.5e-13; clocks < 8e-35 J;
  exact inputs; zero Rust unconverged samples for these deterministic fixtures.
- Preserved separate seeded randomized historical demux baselines, including
  explicit-vector scheduling and rejection of the supplied, unsatisfied truth table.
- Investigated mode differences: upstream overwrites stability for every cell.
  Generated corrected C isolates the cause (demux mode difference ~0.23348).
  No changes to scientific equations were required.
- Historical default randomized corrected demux has one iteration-limited sample
  at cap 100, resolved at cap 1000. This is explicitly regression-tested, not
  presented as a fully converged historical reference.
- Added CI jobs for reference rebuild/repeatability/provenance, numerical tests,
  debug/release core/CLI and GUI-feature compilation/tests. Formatted Rust code.

## Validation commands

```sh
cargo fmt --all
cargo clippy --all-targets --features gui -- -D warnings
cargo test --all-targets
cargo test --release --all-targets
cargo test --features gui --all-targets
cargo check --features gui --all-targets
python3 -m unittest discover -s tools/reference -p 'test_*.py' -v
python3 tools/reference/regenerate.py --check
python3 tools/reference/regenerate.py --portable-check
```

The earlier numerical-validation pass reported 14 integration tests (9 regression,
4 numerical, 1 executable CLI), six Python tests and strict/portable C checks.
The expanded final editor/GUI verification results below supersede those Rust
counts. Strict checking was not rerun in the final pass; portable checking was.

## Final independent verification (2026-11-12)

Read the repository instructions, README, roadmap, current editor/legacy/GUI code
and tests, and relevant original C defaults, substrate snapping, rounding, charge
rendering, overlap rules and bus-index serialization. No concrete editor/GUI defect
was reproduced in this pass, so no behavior or test changes were needed. Preserved
all existing staged/unstaged/untracked work; no scientific code, reference fixture,
tolerance or justfile change. Formatting produced no additional Rust changes.
The editor backend already existed when the GUI baseline ran: **no untouched
original baseline is claimed**.

Environment: Linux, rustc 1.99.0 (b940084d7), cargo 1.99.0. Actual commands, all exit 0:

```sh
cargo fmt --all
cargo test --no-default-features --all-targets
cargo test --release --no-default-features --all-targets
cargo test --features gui --all-targets
cargo test --release --features gui --all-targets
cargo clippy --no-default-features --all-targets -- -D warnings
cargo clippy --release --no-default-features --all-targets -- -D warnings
cargo clippy --features gui --all-targets -- -D warnings
cargo clippy --release --features gui --all-targets -- -D warnings
python3 -m unittest discover -s tools/reference -p 'test_*.py' -v
python3 tools/reference/regenerate.py --portable-check --build-dir /tmp/qca-final-verification/c-reference
cargo test --doc --no-default-features
cargo test --doc --features gui
```

| Configuration | CLI | Editor | Numerical | Regression | GUI | Total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Core debug | 1 | 13 | 4 | 9 | — | 27 |
| Core release | 1 | 13 | 4 | 9 | — | 27 |
| GUI debug | 1 | 13 | 4 | 9 | 12 | 39 |
| GUI release | 1 | 13 | 4 | 9 | 12 | 39 |

All passed, none failed/ignored/filtered; empty library/CLI unit-test targets
contribute zero. These are 132 executed Rust tests across overlapping builds,
not 132 distinct tests. All four Clippy runs passed with warnings denied.
Both additional debug doc-test configurations passed (zero doc tests present).
Final whitespace diff checking passed, and a second formatting run succeeded.
Six Python infrastructure tests passed. Portable C rebuilt wire, inverter,
majority and demux in both modes: eight cases, 1280 samples each, repeated and
seed-independent byte checks plus saved-integrity/provenance and bounded numeric
comparison passed. Existing upstream C warnings are not Rust Clippy failures.
Logs and article response were retained locally under /tmp/qca-final-verification
(temporary machine-local artifacts, not committed evidence or permanent storage).

The 13 editor tests cover lossless/opaque records and CRLF, stable IDs across edits
and branches, atomic failures, same-layer overlap, negative snapping ties,
substrates/multilayer mapping, group moves/properties, drag/history/savepoints,
dot/attached-label translation and cross-session identities. The 12 GUI tests
cover keyboard zoom/focus/layout, reset/anchoring, Escape cancellation, snapped
properties/save/new, stale settings/document/engine/cancelled workers, ribbon and
menu panel retention, actual background-worker completion, emitted dot paint
geometry, invalid-grid load atomicity, layer-local overlap and occupancy/colors.
They are headless application tests, not native-window or visual acceptance tests.

README now documents creation/deletion/clock/role editing, the public editor APIs,
session-ID versus vector-index/reload semantics, bus rejection, permissive research
movement versus editor placement, transactional identity/savepoints, saved-charge
occupancy and camera-only zoom. C citations verify 18 nm cell size, 5 nm dots,
20 nm new-design grid (derived 2 nm edge gap), and origin-relative negative half
ties. The standalone substrate initializer's 10 nm spacing is distinguished from
new-design defaults. Minimal Rust new documents do not clone all C default layers.

Article retrieval actually attempted:

```sh
curl -L --max-time 60 -D /tmp/qca-final-verification/article-headers \
  -o /tmp/qca-final-verification/article-body \
  -w '\nHTTP %{http_code}; final URL %{url_effective}\n' \
  https://onlinelibrary.wiley.com/doi/10.1155/je/9541510
```

Final URL unchanged; HTTP/2 **403**, Cloudflare challenge, 5490-byte HTML body,
curl exit 0 (transport completed, not article retrieval success). No article text
was obtained or used as evidence. This does not establish universal unavailability.

CI now includes GUI release all-target tests and debug/release warning-denied
Clippy, plus core release Clippy. Hosted workflow execution remains unverified.
Remaining desktop acceptance: native file/discard dialogs and portals; save/reopen
in the original GUI; window close behavior; X11 and Wayland rendering/input;
real trackpad/key layouts; fractional/multi-monitor DPI and GPU output. Tests do
not validate physical display scale. Remaining feature gaps include copy/paste,
rotation, bus/layer editing, persistent reload IDs, GUI vectors, animated simulation
charge display and full legacy CAD parity. Scientific limitations below remain;
no coherence or energy engine was started.

## Remaining limitations / next validation work

- This establishes bounded implementation parity, not independent experimental
  validation or proof that upstream's physical approximations are correct.
- Add crossings, rotated/fixed cells, multilayer geometries, buses, metastability,
  and research-specific timing/circuit fixtures before expanding scientific claims.
- The C runner currently covers exhaustive input schedules, not vector-table
  schedules; explicit vectors currently have Rust historical/truth-table coverage.
- The historical demux vector waveform does not satisfy its supplied truth table.
  At phase 0.5 outputs are released; at hold phase 0.375 row (1,0) still produces
  negative c0004 instead of positive. The historical export reproduces unchanged;
  tests reject the functional claim. Circuit truth/timing and vector-mode C parity
  remain unresolved; no equations or truth fixtures were altered to force a pass.
- No randomized C/Rust equivalence: RNG algorithms differ. Deterministic references
  intentionally disable all shuffling via the documented generated-copy guard.
- Upstream's integer layer separation behavior is unchanged and unexercised by
  these single-layer fixtures. Internal-cell traces and per-sample C convergence
  diagnostics are not exported by this runner.
- Strict reference bytes/provenance depend on the recorded compiler/libm versions.
  Portable checking uses numerical tolerances but still requires strict source,
  mapping, options, saved-result integrity and same-host byte repeatability.
- Upstream deprecation/pointer-width warnings remain visible in C build logs;
  upstream sources are not rewritten to silence them. Rust warning checks are
  separate from upstream compatibility diagnostics.
- GUI-feature builds/tests are not interactive GUI validation. Manually test
  rendering, dialogs, shortcuts and save/reopen on X11 and Wayland.
- Do not implement coherence-vector or energy engines as part of this task.
  Their future implementation requires a separately approved validation protocol.

## Focused viewport interaction update (2026-11-12)

- Unified Select/Move: removed the separate Move ribbon mode; Select clicks select and drags perform snapped movement. Numeric movement remains in the existing right panel. Click-only selection has no edit history; completed drags retain one-step undo and Escape cancellation.
- Empty-space double-click places exactly one snapped cell using current placement defaults without changing mode. The second click is consumed. Existing-cell gestures never add, including Delete's first-click removal. Add retains immediate first-click placement. Hidden-cell and snapped overlaps remain atomic failures; busy simulations and outside-viewport clicks cannot quick-place.
- Regression tests were added before implementation (empty double-click failed against the original behavior). Adapted drag/cancellation tests to Select and added click-only, all-mode double-click/default/undo, existing-cell, busy/outside and hidden/snapped-overlap coverage.
- Verified: `cargo fmt`; `cargo test --features gui` (44 passed: 17 GUI + 27 core/CLI/numerical); `cargo test` (27 passed); `cargo clippy --all-targets --features gui -- -D warnings`; `cargo clippy --all-targets -- -D warnings`. Numerical suite and scientific implementation unchanged.
- Limitations: synthetic headless events only; physical mouse double-click timing, GPU rendering and window-system behavior still require manual desktop acceptance. Ordinary first-click tool semantics remain intentional, so Delete removes an occupied cell on the first click rather than delaying it to distinguish a later double-click.

## Review branch port

See [current parity, provenance, and remaining work](PORTING.md#current-parity). This supersedes the historical feature inventory and scope in the prior validation entries.

The follow-up adds native drawing labels, editable clock regions with explicit phase application, a print-ready page, selected-cell energy trace comparison, bus lanes, and path dialogs. See [compatibility and acceptance notes](PORTING.md#drawing-clock-regions-print-and-diagnostics).

Native substrate bounds and snap-grid editing have a verified lossless checkpoint. See [substrate compatibility and checks](PORTING.md#native-substrate-checkpoint). The ruler and multi-page compositor remain open.

Native ruler editing and legacy file round-tripping are verified. See the [ruler checkpoint](PORTING.md#native-ruler-checkpoint). The multipage compositor remains open.

The [tiled print checkpoint](PORTING.md#tiled-print-checkpoint) adds fit-to-grid pages in the GUI and CLI. Fixed-scale sizing, custom margins and per-layer print options remain open.

Fixed-scale page counts and clipping are verified through the GUI, CLI, and PDF conversion. See [fixed-scale pagination](PORTING.md#fixed-scale-pagination). Custom margins and per-layer print settings remain open.

The [custom margin checkpoint](PORTING.md#custom-print-margins) adds per-edge millimeter settings and verifies their effect on pagination.

The [print layer checkpoint](PORTING.md#print-layer-selection) adds explicit layer selection and verifies its effect on content and page bounds.

The [native print outlines checkpoint](PORTING.md#native-print-outlines) adds substrate and ruler outlines, including their contribution to the selected layers' page bounds.

The [custom paper checkpoint](PORTING.md#custom-paper-dimensions) adds millimeter dimensions to the GUI and CLI. PDF checks cover the MediaBox and fixed-scale page counts in both orientations.

The [native PostScript checkpoint](PORTING.md#native-postscript) adds CLI and GUI export using the same scene and pagination as HTML. Ghostscript verified custom paper, multi-page drawing output and a five-sheet export from the GUI dialog.

The [paper preset checkpoint](PORTING.md#paper-presets-and-input-units) adds all 23 named sizes from the C dialog and accepts millimeters, centimeters, inches and points for custom dimensions and margins.

The [Linux queue checkpoints](PORTING.md#linux-cli-queue-submission) add explicit CLI and GUI submission through CUPS `lp`. The transport and GUI tests use isolated fakes. System queue authorization, filter compatibility and physical printing remain open.
