# QCADesigner-RS — 0.1.0-alpha.1

Experimental native Rust migration of QCADesigner-E. The authoritative source, executable reference revisions, and limits of numerical validation are recorded in [PORTING.md](PORTING.md).

## Build and run

Install a recent stable Rust toolchain and Cargo. On Arch Linux, `sudo pacman -S rust` is sufficient for the core. On Linux, the desktop additionally needs the usual OpenGL/X11 or Wayland runtime libraries; `rfd` uses a native/portal file picker. Install the appropriate desktop portal if dialogs fail.

```sh
cargo test
cargo run --bin qca -- inspect examples/wire.qca
cargo run --release --bin qca -- simulate examples/wire.qca --samples 256 --output traces.csv
cargo run --release --features gui --bin qca-gui -- examples/wire.qca
```

With [just](https://just.systems) installed, `just` or `just run` launches the desktop
with the example wire circuit. Use `just run circuit.qca` to open another circuit,
or `just cli inspect examples/wire.qca` to run the CLI. Recipes are defined in the
[justfile](justfile).

The core library and CLI have no third-party runtime dependencies. GUI dependencies are optional. Core, release, CLI and GUI compilation/tests have now been exercised; see [validation results and limitations](ROADMAP.md). The parity matrix records the native X11 workflows exercised and remaining platform coverage.

## Current scope

- QCADesigner 2.x text-file parsing, four-dot cell geometry, clock zones, cell roles, labels, and cell-layer positions. Unknown records (including buses, substrate and standalone drawing objects) are preserved in the original text. Movement changes coordinates in the cell block, its dots, bounding boxes and attached label. LF/CRLF endings and opaque nested records are preserved by tested roundtrips/edits; non-UTF-8 files are not supported. Cell IDs are stable within an editor session, including structural edits and history, but are reassigned from serialized order on reload (see below).
- Native bistable model: electrostatic kink energies, four-phase clamped cosine clocks, exhaustive and explicit vector input sequences, seeded update-order randomization, iteration limits, CSV traces and convergence diagnostics.
- Desktop: new/open/save/save-as with discard confirmation, selection, cell placement/deletion, snapped drag/numeric movement, role/clock/label/fixed-polarization editing, cell/layer display, undo/redo, camera scrolling/zoom and panning, integrated settings, background simulation, cancel, waveform preview and CSV export.
- CLI: inspect, move, simulate, bounded single-cell displacement sweep with explicit truth table and sample timing, streamed results.
- Native coherence-vector and energy engines, native vector tables and buses, graph import/export, and transactional cell, cell-layer, and bus edits. See the [parity matrix](PORTING.md#current-parity) for coverage and limits.

## Editor APIs and legacy behavior

- [`Design`](src/legacy.rs:399) supplies empty documents, insertion/deletion, cell property edits, substrate-grid extraction and atomic group translation. [`Editor`](src/editor.rs:88) adds selection, tools, transactional history, drag previews and savepoints. [`Design::cell_index()`](src/legacy.rs:404) maps a session cell ID to the current simulation-vector index: IDs must not be used as vector offsets after structural edits. Fresh IDs are not reused after undo/branching in an editor session. Reload assigns IDs from file order; external truth-table headers must be reviewed after structural edits and reload.
- [`Design::move_cell()`](src/legacy.rs:292) remains a permissive research displacement API. Editor group moves/placement reject interior rectangle overlap on the same cell layer; touching edges and cross-layer overlap are allowed. Loading does not globally reject existing overlaps. This is not a general rotated-cell collision system.
- Bus members follow cell identities during supported edits. Exhaustive inputs use bus order followed by ungrouped inputs. Legacy vector-table columns use serialized I/O order. Malformed buses are preserved for roundtrips and rejected by operations that need to resolve their members.
- Grid snapping uses each substrate's bounding-box origin and saved spacing, not its center. Multiple grids can be selected; without a substrate the GUI uses origin (0,0), spacing 20 nm. Invalid grids reject document replacement atomically. [`Grid::snap()`](src/editor.rs:41) follows upstream [`qcad_substrate_snap_point()`](reference/QCADesigner-E/QCADesignerE/src/objects/QCADSubstrate.c:190) and [`NINT`](reference/QCADesigner-E/QCADesignerE/src/objects/object_helpers.h:41): half ties go away from zero relative to origin, including negative ties. Coordinates outside the supported legacy integer range are rejected. Group moves snap the anchor while retaining relative offsets; grid changes are UI state, not serialized substrate edits.
- Upstream defaults are **18 × 18 nm cells and 5 nm dots**, verified in [`QCADCell.c`](reference/QCADesigner-E/QCADesignerE/src/objects/QCADCell.c:327). A newly created upstream design explicitly uses **20 nm substrate spacing** in [`design_new()`](reference/QCADesigner-E/QCADesignerE/src/design.c:112), yielding a derived **2 nm edge gap** for adjacent unrotated 18 nm cells. This is not a universal physical gap requirement: the substrate object's standalone initializer uses 10 nm in [`QCADSubstrate.c`](reference/QCADesigner-E/QCADesignerE/src/objects/QCADSubstrate.c:137), and files can specify other spacing. The Rust empty document is a minimal cell-layer document, not a clone of all upstream default drawing/substrate layers.
- Dot occupancy is rendered from saved dot charge as filled diameter fraction charge/QCHARGE, matching [`QCADCell.c`](reference/QCADesigner-E/QCADesignerE/src/objects/QCADCell.c:1053). Zero is unfilled; fractional charges are fractional fills; invalid/nonphysical charge is unknown/unfilled, never an invented binary electron. Clock-zone color is independent of role; role text and labels are separate. The canvas shows saved geometry and charge by default. The Results panel can preview I/O charge at a selected recorded sample. Tests inspect emitted paint shapes as well as occupancy calculations.
- Transactions are atomic; rejected/no-op commands do not create history or dirty the document. A drag previews separately and commits as one undo step; Escape cancels it. Savepoints change only after successful saves; undo to a saved identity clears dirty state, redo restores it. Undo restores document identity; separate sessions have unique identities. Simulation acceptance also keys every configuration field, engine and cancellation generation, rejecting stale/completed cancelled workers. Selection/camera changes do not dirty the document.

These APIs and headless GUI tests are implemented, but this alpha does not promise a stable public API or complete upstream CAD parity. The GUI baseline was exercised **after the editor backend was already implemented**; it is not an untouched-original baseline comparison.

## Viewport controls

**Select.** Click a visible cell to select it, or Shift-click to toggle it. Drag a cell to move the selection on the snap grid. Drag from empty space to box-select visible cells, or hold Shift to add the boxed cells to the selection. Cell properties appear in the right panel whenever cells are selected. Right-click a cell and choose **Delete selection**, or press **Delete** while a text field is inactive. Right-clicking an already-selected cell preserves the group.

**Add.** Click to place a cell or drag to place cells along the snap grid. A stroke skips occupied sites on its destination layer, previews up to 256 sites, and commits as one undo step on release. Escape cancels the stroke. Double-click empty space in Select to place one cell without switching tools.

Role, phase, label, and fixed-cell polarization changes take effect immediately on the selected cells. **New cell properties** sets the defaults for future placements.

Use **Ctrl+Z** to undo a circuit edit and **Ctrl+Shift+Z** or **Ctrl+Y** to redo it. A focused text field handles its own undo and redo.

While the pointer is in the viewport (and a text field is not active): Ctrl+plus / Ctrl+equals and Ctrl+minus zoom, Ctrl+0 resets to 2 logical pixels/nm (100%), Ctrl+wheel zooms at pointer, wheel pans vertically, Shift+wheel pans horizontally, middle-button drag or Space+left drag pans, arrows pan continuously (Shift faster), Home fits visible circuit, F fits selection, Esc cancels a drag or clears selection. Trackpad zoom uses egui's zoom gesture. Zoom changes only the camera, not menu/ribbon fonts, global UI scale or simulation-panel layout; headless event tests cover keyboard scope, text-field focus, reset and coordinate anchoring. The simulation side panel contains the engine selector and inline expandable advanced controls; no nested engine dialogs. File/View menus and edit-ribbon actions retain the simulation/results panel.

## Final verification and desktop limitations

See [exact commands and counts](ROADMAP.md#final-independent-verification-2026-11-12): core debug/release each passed 27 tests; GUI-feature debug/release each passed 39 (the same 27 plus 12 headless GUI tests). All four all-target Clippy configurations passed with warnings denied. Six Python tests and all eight portable C cases passed. CI includes GUI release tests and debug/release Clippy; hosted CI execution is not claimed here.

The article [DOI 10.1155/je/9541510](https://onlinelibrary.wiley.com/doi/10.1155/je/9541510) was actually requested on 2026-11-12 using curl with redirects and a 60-second timeout. It returned HTTP **403**, Cloudflare challenge HTML, not article contents. Availability from this environment was blocked; no article-derived geometry or scientific claims were verified. The defaults above are C-source evidence only.

Native desktop rendering, real file/discard dialogs, portal availability, OS close behavior, keyboard-layout differences, real mouse/trackpad gestures, X11/Wayland integration and fractional/multi-monitor DPI remain manual acceptance work. Synthetic egui frames and paint-shape assertions do not validate GPU output, window-manager behavior or physical display scaling. Camera 100% is logical pixels/nm, not physical nanometers. See the port matrix for the current native GUI checks.

## Research workflow

```sh
cargo run --bin qca -- inspect examples/wire.qca
cargo run --bin qca -- move examples/wire.qca --cell c0002 --dx 0.5 --dy 0 --output moved.qca
cargo run --release --bin qca -- experiment examples/wire.qca \
  --cells c0002 --radius 1 --step 0.5 --max-cases 100 \
  --truth-table examples/wire-truth.csv --cycles 2 --phase 0.5 \
  --samples 256 --output experiment.csv
```

The included wire and truth table are **synthetic fixtures**, not upstream examples. Replace them with your circuit and experimentally validated timing. The example tests a single input and output. The header must list each input and output cell ID exactly once; column order is arbitrary; values are 0/1 (or -1/+1). A sweep moves one selected cell at a time on a Cartesian grid clipped to the requested radius, checking the intact circuit first. The final clock cycle of each input row is sampled at the explicitly specified phase (0 = cycle start, 0.5 = halfway). Clock zone offsets mean you must choose a phase appropriate for your output cells; a single shared phase may be insufficient for outputs in different clock zones. This is not a general sequential-circuit verifier. It does not infer latency. `--cycles` must be chosen to allow settling. Output polarization must exceed the positive/negative threshold (default 0.5); unconverged samples fail the experiment. Sweeps are sequential, bounded by `--max-cases`, and flush rows as they finish. CLI output files must not already exist, to prevent accidental replacement of the source circuit or previous results. Interrupting leaves partial CSV results; resumption is not implemented. Use `--help` for options. `--truth-table` on `simulate` drives explicit input rows. Add `--verify-phase` and `--cycles` to check expected outputs. A failing row produces a nonzero exit, the sample and output ID, and the observed polarization. For energy verification, set duration to the clock period times cycles per row times the number of input rows.

## Scientific provenance and deviations

The implementation follows the branch's `QCADesignerE/src/bistable_simulation.c`, `simulation.c`, `global_consts.h`, `objects/QCADCell.c`, `objects/QCADDesignObject.c`, `objects/QCADLayer.c`, and `design.c`. Original copyrights: Konrad Walus (2002), Gabriel Schulhof, and other QCADesigner / QCADesigner-E contributors. See the upstream repository for original notices and history. The upstream root LICENSE and QCADesignerE/COPYING are different. See [licensing and source map](PORTING.md) and the individual upstream notices.

The equations/defaults are translated into Rust, not generated by an automated C translator. The solver uses the upstream physical constants, dot charge parity, strict 3D center radius, inter-layer distance, fixed-cell polarization, clamp, and saturation thresholds. Important known differences:

1. Original C replaces the `stable` flag each time it updates a cell; this can stop after the last cell is stable even if previous cells are not. Default Rust mode accumulates stability across the whole circuit. `--legacy-convergence true` reproduces the flag overwrite for comparison.
2. Seeded SplitMix64 replaces C `rand()`. The original performs an initial shuffle even when randomization is disabled; Rust skips all randomization when requested. The reference harness guards that initial shuffle only in checked generated source copies. Matched deterministic runs now agree within the documented tolerances; randomized C/Rust parity is not claimed. Neighbor accumulation order may differ.
3. Exhaustive input order follows legacy bus membership. Explicit vectors support native active masks or CSV truth-table rows keyed by cell ID. Bistable and coherence support configurable cycles per row. Energy clock periods are specified in seconds.
4. No claim of parity in cell modes, trace ordering, malformed/older files, complex designs or physical behavior. No in-process parallelization. Pairwise neighbor construction is O(N²). Coincident dot coordinates are errors, not ignored. The GUI does not render all original object types.
5. Eight deterministic C/Rust circuit/mode cases now pass automated regression. These cover only a bounded single-layer bistable subset, not general scientific validation. Historical randomized demultiplexer exports remain separate Rust-only baselines.

## Automated bistable numerical regression

The headless harness compiles the **actual upstream parser, object model and bistable engine**, not a second implementation of the equations. Wire, inverter, majority and demultiplexer references retain separate legacy and corrected-convergence results. The original submodule and historical root CSVs are never patched or overwritten. See [reference reproduction, provenance and generated-copy patch details](tests/reference/README.md).

```sh
git submodule update --init --recursive
# Debian/Ubuntu C-reference prerequisites:
sudo apt-get install build-essential pkg-config libglib2.0-dev
cargo test --all-targets
cargo test --release --all-targets
python3 -m unittest discover -s tools/reference -p 'test_*.py' -v
python3 tools/reference/regenerate.py --check
# Different compiler/libm: numerical comparison, still byte-repeatable per host:
python3 tools/reference/regenerate.py --portable-check
# Deliberately replace C references/provenance only after reviewing differences:
python3 tools/reference/regenerate.py
```

The [reusable comparator](src/regression.rs) aligns by column ID, requires identical sample counts/schema and contiguous zero-based sample indices, and rejects malformed, empty, duplicate and non-finite data. It reports category, failure count, worst sample/column, maximum absolute error and first mismatch with expected/actual values and allowed error. It supports explicit sample selections and caller-configurable absolute/relative tolerances; the acceptance rule is absolute error ≤ absolute tolerance + relative tolerance × absolute reference value. No interpolation, time shifting, missing-column skipping or silent resampling is performed.

The [numerical tests](tests/numerical.rs) compare input vectors exactly; clocks use 1e-32 J absolute plus 1e-12 relative tolerance; full output and settled polarization use 1e-10 absolute plus 1e-10 relative tolerance. These are independent of the engine's 0.001 convergence criterion. Settled samples are selected separately for each output at the end of each low-clock hold plateau (excluding sample zero and the incomplete final plateau). This tests numerical settled parity, not inferred logical latency. The three small fixtures additionally check wire/inverter/majority logic at these hold samples with a 0.5 polarization threshold. Full-waveform comparison includes startup and transitions. Negative tests exercise schema, sample, non-finite, selection and tolerance failures. All eight deterministic Rust cases report zero unconverged samples and are seed-independent with randomization disabled.

Historical root demultiplexer results reproduce with default configuration, seed 42 and randomization enabled: exhaustive corrected/legacy at 12800 samples, and explicit truth rows with four cycles per row for the vector export. They are tested independently and are **not upstream C evidence**. The historical corrected exhaustive run reports one iteration-limited sample at the default 100-iteration cap; increasing only the cap to 1000 resolves the diagnostic. The test preserves that limitation rather than changing the scientific equations. Explicit vectors check the scheduled inputs. **The supplied demux truth table is not satisfied by its historical waveform**: at phase 0.5 outputs are released (small polarization); at output hold phase 0.375, row (1,0) still has negative c0004 where the truth table expects positive. Tests require verification to reject these cases. Circuit truth/timing and explicit-vector C parity need further investigation before functional claims; numerical reproduction is not truth-table validation.

Observed matching C/Rust output errors are below 1.5e-13; clock errors are below 8e-35 J. Large legacy/corrected differences (up to 0.234 polarization in demux) are caused by upstream's per-cell stability overwrite, isolated by a single checked generated-copy change. No physical equations were changed. CI rebuilds C references with portable numerical checking, verifies same-host repeated/seed-independent bytes, and runs debug/release Rust regressions. Strict byte/provenance checking remains available on the recorded toolchain.

## Acceptance plan before research use

1. Build and test this code; fix any compilation or dependency issues.
2. Clone the original branch separately and follow its build instructions. Use the original GUI/batch tooling to produce trace fixtures for wire, inverter, majority gate, crossings, multilayer and your research circuits. Keep exact circuit/options, input vector ordering and sample counts.
3. Run the Rust simulator with identical inputs and configuration. Start with nonrandomized runs and legacy convergence for diagnostic comparison; account for original initial shuffle. Compare full input/output and clock traces with documented absolute/relative tolerances; compare convergence and classification across multiple seeds. Do not tune tolerances merely to hide differences.
4. Test roundtrip with genuine upstream .qca fixtures, opening moved files in the original UI; verify buses, attached labels, dot coordinates and multilayer geometry. Test GUI shortcuts on X11 and Wayland.
5. Validate energy against published examples and extend device-level, multilayer and clock-shape coverage. See the current parity matrix for remaining workflow gaps.

The alpha intentionally prioritizes a working implementation path over a complete rewrite. Full parity requires additional engineering and reference validation.


## Time-dependent simulation and legacy workflows

```sh
cargo run --bin qca -- simulate examples/wire.qca --engine coherence --randomize false --output coherence.csv
cargo run --bin qca -- simulate tests/reference/wire.qca --engine energy --randomize false --output wire.sim --format qcad --energy-output energy.csv
cargo run --bin qca -- graph-csv wire.sim --output waveforms.csv
cargo run --features gui --bin qca-gui -- --graph wire.sim
```

Select an engine from the Simulation panel. To drive native vector rows, expand **Input vectors**, enable **Use vector table**, and open a table or enter its magic header, mask and rows in the editor. CLI users can pass `--vector-table FILE`. The first bit row is the active mask. Inactive inputs become simulated cells for that run. The waveform includes active inputs and outputs. The Graph menu opens saved simulation files and shows the current run with a sample cursor, zoom, and trace visibility. Results can export waveform CSV and, for energy runs, aggregate and per-cell complete-cycle energy in eV. The graph displays bus bits at the cursor with an adjustable polarization threshold. The Edit menu offers selection copy/paste, 45° dot rotation, cell-layer insertion, renaming, reordering and empty-layer deletion, and bus creation/removal. `qca --help` lists scripted edit equivalents with one-based layer numbers. Pre-2.0 QCELL/QDOT files are imported into editable 2.x documents.

The sample axis of a dynamic CSV indexes recorded points. The CLI reports the physical interval between recorded points. The energy CSV uses eV for bath, clock, I/O, and their signed balance. The energy model estimates dissipation under the configured simulation assumptions. See [numerical coverage and limitations](PORTING.md#current-parity).

### Drawing, print and selected-cell diagnostics

Open **Drawing** to add or edit a standalone label or clock rectangle. Enter world bounds in nanometers or pick two corners in the canvas. Use **Apply saved region to cells** to write the phase to cells whose centers fall inside the rectangle. This operation is undoable. The C application keeps the resulting cell phases when resaving the design. Editable clock rectangles use Rust metadata.

**File → Print-ready page** exports a self-contained HTML page. Open it in a browser and choose Print or Save as PDF. The **Graph** window draws bus transitions and uses `?` for bits between the polarization thresholds.

In the energy engine, select a normal or output cell in the canvas, choose **Trace cNNNN**, and run. Export the diagnostic CSV from Results. The CLI equivalents are `qca print CIRCUIT.qca --output PAGE.html`, `qca edit --op add-annotation` and `--op apply-region`, and `qca simulate --engine energy --trace-cell c0002 --diagnostic-output CELL.csv --output WAVE.csv`. Add `--diagnostic-stride N` to record every Nth step. The full command syntax is in `qca --help`.

Design, graph, and vector-table dialogs accept paths directly and also offer Browse where a host picker is available. These dialogs ask before replacing a file. Document replacement and window close ask before discarding unsaved circuit changes.

The Drawing panel also edits native substrate bounds and snap spacing. To add a substrate from the CLI, use `qca edit DESIGN.qca --op add-annotation --x 0 --y 0 --width 220 --height 80 --grid-spacing 20 --output WITH-GRID.qca`. Use `inspect --annotations true` to find an existing substrate's ID before updating it with `set-annotation`.

Choose **Drawing → Ruler** to capture two canvas points or enter ruler bounds in nanometers. Horizontal and vertical rulers can use zero height or zero width. The CLI equivalent is `qca edit DESIGN.qca --op add-annotation --ruler true --x 0 --y 25 --width 80 --height 0 --output MEASURED.qca`. Use the annotation ID with `set-annotation` to move or resize it.

**Tiled printing.** In **File → Print-ready page**, enable **Tile across sheets** and choose the grid. All sheets use the same fitting scale. The default order is across rows, and centering applies to the whole assembled grid. Open the exported HTML in a browser and use Print or Save as PDF.

```sh
qca print DESIGN.qca --pages 2x3 --page-order down --center true --output TILE-SET.html
```

Omit both `--pages` and `--scale` to fit the design on one sheet. An explicit grid can contain up to 64 sheets.

For a fixed physical scale, select **Use fixed scale** after enabling tiled printing. The exporter computes the sheet count from the selected paper and scale. For example, `qca print DESIGN.qca --scale 0.5 --output SCALED.html` allocates 0.5 mm on paper per nanometer in the design. Print at 100% and disable the browser's headers and footers to preserve that scale.

Set each sheet edge under **Margins** or use `--margins TOP,RIGHT,BOTTOM,LEFT`, for example `--margins 20,25,15,35`. Each edge defaults to 12 mm. Margins apply to the selected paper orientation in all three print modes. They must be finite and nonnegative and leave room for the drawing and its 12 mm title band.

Choose **Paper preset** or pass `--paper Legal`. The available names are Letter, Legal, Ledger, 10x14, 11x17, A0 through A10, and B0 through B6. A4 remains the default, and `--letter true` still selects Letter. For a custom sheet, enable **Custom paper size** or pass `--paper-size 140.5x240.5` in width-by-height order. Landscape swaps the two dimensions and keeps the margins on their named edges. Use the paper size specified by the exported page when printing or saving to PDF.

Use **Units** or `--units mm|cm|in|pt` to enter custom dimensions and margins. Millimeters are the default. The input unit does not affect named paper presets or the fixed scale, which is always in paper mm per design nm.

Open **Layers to print** in the print dialog to choose which layers contribute to the drawing and its page bounds. An open print dialog starts with the visible layers checked, and you can also check a hidden layer for that export.

```sh
qca inspect DESIGN.qca --layers true
qca print DESIGN.qca --layers 1,3 --output SELECTED.html
```

Use the `print_layer` numbers from the layer listing. They count all layer records in file order, including drawing layers. Omitting `--layers` uses the visible layers.

Substrates print as plain outlines. Rulers print as outlines or thin lines when drawn along a single axis. Their saved bounds count toward the page layout. The substrate grid and ruler graduations are canvas features, and the print exporter omits outlines below the original compositor's minimum stroke width.

Choose **PostScript** under **Format** in **File → Print-ready page** to export a native vector `.ps` file using the current paper, margins, layers and tiling settings. Switching formats updates the suggested filename extension. If you leave off the extension, the dialog adds it before checking whether the output file already exists.

```sh
qca print DESIGN.qca --format postscript --pages 2x1 --output DESIGN.ps
```

PostScript uses a Latin-1 font and substitutes `?` for unsupported glyphs. HTML remains the default and supports Unicode labels.

On Linux, choose an existing CUPS queue with `--printer QUEUE` to submit PostScript through `/usr/bin/lp`. Use `--output` for file export, or `--printer` for submission. The queue name starts with an ASCII letter or digit and can also contain dots, underscores, and hyphens. `--copies N` is optional and defaults to one. An accepted submission means the queue has received the job. [CUPS lp manual](https://openprinting.github.io/cups/doc/man-lp.html)

In the Linux GUI, open **File → Print-ready page**, choose **Printer** as the destination, enter an existing queue name, and click **Submit to printer**. The GUI submits one copy and reports the result in the status bar. The print dialog opens with **File** selected.
