# QCADesigner-E port

## Sources and notices

The Rust baseline is mteXD/qcadesigner-rs master at `9c738029b9cba82fb3b93f2b01ef861708dad987`. The authoritative source is [FSillT/QCADesigner-E at 3bc9030](https://github.com/FSillT/QCADesigner-E/tree/3bc90302bddacebfff838c74fb91cc56500387ea). The existing reference submodule pins mteXD's executable build/dialog fixes at `c3ece0249e2fbcb6287426058b8327bbc7588252`.

[LICENSE](LICENSE) reproduces the upstream root GNU GPL version 3 text. [QCADesignerE-COPYING](licenses/QCADesignerE-COPYING) reproduces the program directory's GNU GPL version 2 text. Individual source banners identify copyright holders, contributors and modifications. For instance the numerical engines say “Copyright 2002 Konrad Walus” and “All Rights Reserved”, object implementation banners credit Gabriel Schulhof and the energy extension identifies MOD_PN+:FST. The banners and the upstream publication citation request are reproduced in [UPSTREAM-NOTICES](licenses/UPSTREAM-NOTICES). Consult the indicated files for their notices and terms. The build-fix fork supplies executable reference results.

| Rust area | Upstream sources under QCADesignerE/src | Baseline coverage |
|---|---|---|
| sim.rs | bistable_simulation.c, simulation.c, global_consts.h, objects/QCADCell.c | Deterministic bistable wire, inverter, majority and demux, two convergence modes |
| legacy.rs, editor.rs | design.c, fileio.c, objects/QCADCell.c, objects/QCADLayer.c, objects/QCADDesignObject.c, objects/QCADSubstrate.c | 2.x text and opaque preservation, transactional single/multi-cell edits |
| experiment.rs, regression.rs | Rust-specific | Seeded displacement sweeps, waveform tolerances, independent truth predicates |
| GUI | Rust egui implementation | Drawing, placement, selection, editing, bistable worker and graph |
| Coherence, energy | coherence_vector.c/.h, coherence_vector_energy.c/.h | Missing at baseline |
| Legacy vectors/buses | vector_table.c, design.c | ID-based explicit CSV at baseline. No native vector-table or exhaustive bus support |
| print.rs, print/ | print.c, print_util.c, print_properties_dialog.c, objects/QCADPrintDialog.c, objects/QCADSubstrate.c, objects/QCADRuler.c | Print-ready HTML, native PostScript and Linux queue submission added on the review branch |

Independent truth checks are necessary even for exact C agreement. The checked-in historical demux rejects row D=1, S=0 at the documented hold phase. Keep the failing functional case and the passing waveform regression separately.

## Dynamic engine fixtures

Run `git submodule update --init`, then `python3 tools/dynamic-reference/generate.py` and `cargo test --test dynamics`. The generator builds the original engines using the checked-in submodule. Each generated copy guards the unconditional initial shuffle when randomization is disabled. Labels in a temporary wire copy identify cell IDs. The energy adapter reads only populated I/O traces because C allocates extra, empty output slots. Each run starts a fresh process. The source engines in the submodule match the authoritative revision byte-for-byte.

The single-layer, four-cell wire uses 2400 steps at 0.1 fs, 1 K, 1 fs relaxation, 80 nm radius and default clock rails. Energy fixtures use a Gaussian 40 fs clock and input period with a 10 fs slope; these accelerated timings exercise the integrator. Tests compare every input/output/clock sample for Euler and upstream's component-wise RK method. They separately compare per-cycle bath, clock and balance at the five significant digits printed by C. The signed energy balance is a numerical diagnostic. The fixtures establish bounded implementation agreement; they do not establish device accuracy.

## Current parity

| Workflow | Implemented and checked | Remaining limits |
|---|---|---|
| Bistable | Eight pinned C exhaustive cases in legacy and corrected convergence modes. Existing deterministic experiments and demux failure retained. | Seeded Rust and C use different RNGs. |
| Coherence and energy | Full 2,400-point waveforms against pinned C for wire, inverter, majority and demux with Euler. Wire also covers component RK4. Majority adds C native-vector agreement. | Sparse fixture coverage of multilayer structures, inactive inputs and clock shapes. No published device-energy benchmark or experimental validation. |
| Energy reporting | Five-significant-digit cycle comparisons for bath, clock and balance on all four circuits. The demux all-cell comparison uses the reporting-only C adjustment below. | Per-cell cycle CSV includes bath, clock, I/O, balance and whether the cell contributes to circuit totals. Selected-cell time-series export covers upstream diagnostic columns, including directional I/O. |
| Independent logic | All three engines reproduce wire, inverter and majority truth tables at their tested hold phases. The historical demux still fails D=1, S=0 for Y0. | The short energy fixtures exercise numerical agreement with accelerated timings. Energy truth checks use 4 ps clocks, four cycles per explicit row, phase 0.75, and an absolute polarization threshold of 0.4. Complex timing remains open. |
| Legacy formats and buses | Lossless 2.x text edits, 1.x QCELL/QDOT import to 2.x, bus member remapping, native vector tables and legacy graph import/export. CLI opened 19/19 bundled example circuits. C read and rewrote a Rust graph that Rust reopened. | Opaque objects are preserved, with cell-focused rendering and editing. Non-UTF-8, proprietary binary formats, and C GUI interoperability across platforms remain unverified. |
| Rust GUI and CLI | Simulation, cancellation, vector editing, graph cursor and zoom, waveform/energy export, I/O charge preview, cell clipboard/rotation, layer insertion, rename, ordering and empty-layer removal, bus editing, cursor value decoding, and scripted edits. Native X11 exercised an energy run, rendered a graph rewritten by C, and placed and saved a cell in a design then run through C. Drawing labels, clock regions, single-page and tiled print-ready export, and bus-transition lanes are implemented. Native X11 path and discard dialogs were exercised. | See the follow-up verification and external gaps below. |

The coherence and energy initialization retains C's deterministic last-cell stability overwrite, initial driven-neighbor skip, and energy equilibrium initialization sign. The Rust iterator bounds the skip and returns a diagnostic if the bounded initial solve fails. The dynamic results cap records near 3,000 points and emit only recorded samples. Seeded shuffles, nonfinite/divergence errors, and per-process zero-mode state are explicit Rust behavior.

### Demux energy reporting

The original C reporting code puts each cell into one 20 nm bin per layer. The demux has multiple cells in some bins, and a later insertion replaces an earlier cell. Its cycle-2 bath energy is about 0.014558 eV in the original report and about 0.018145 eV with every simulated cell included. The fixture generator runs the original deterministic C adapter, then builds a separate generated copy with one reporting slot per cell. The integrator, energy terms and clock-cycle boundaries remain the same, and generation asserts byte-identical waveforms. The test compares Rust totals to that copy and separately preserves the observed original discrepancy. Neither report changes the demux truth-table result.

The source map also includes legacy graph conversion in `graph.rs` from `fileio.c`, native vector compatibility from `vector_table.c`, and bus behavior from `design.c`. [Original authors](licenses/QCADesignerE-AUTHORS) accompanies the upstream notices.

A scripted coherence run with majority inputs grouped in order c0003, c0001, then ungrouped c0002 agreed with the pinned C engine across all 2,400 samples. The largest input/output absolute difference was below `3e-13`; clock differences were below `8e-35 J`. The CLI regression also exercises a native active mask with an inactive input and checks graph bus membership after conversion.

## Drawing, clock regions, print and diagnostics

| Area | Source and compatibility |
|---|---|
| Drawing | Standalone labels use type-3 Drawing layers and the upstream `QCADLabel` and `QCADDesignObject` records. Rust can add, reposition, resize, recolor, edit and delete them with undo. C accepted and resaved a Rust-edited label. Other object types retain their existing opaque roundtrip behavior. |
| Clock regions | Upstream reserves layer type 2 but its containment table defines no native objects for it. Rust stores editable rectangle and phase metadata on type-2 layers using `qcadesigner_rs.clock_region`. Apply writes ordinary cell clock values for centers inside the rectangle on the selected layer or all cell layers. C ignores the metadata and preserves the applied phase values. C resave drops the editable rectangles. The region action does not alter simulator equations or apply implicitly when a design opens. |
| Print | Upstream `print.c` emits PostScript from visible layers. Rust exports self-contained vector HTML with A4 or Letter, portrait or landscape, and color or monochrome. Open the file and use the browser's Print or Save as PDF. The default export fits the visible circuit and annotations to one page. The opt-in tile grid uses a shared scale across sheets. See the [tiled print checkpoint](#tiled-print-checkpoint). |
| Energy trace | The first 18 numeric columns follow the text emitted by `coherence_vector_energy.c`, with two additional SI columns for total bath and I/O power. Select a simulated cell by ID. Directional terms use the upstream comparison of truncated X coordinates. CSV rows retain actual integration time and diagnostic stride. The 1,000,000-row bound protects memory and can be met by increasing stride. |
| Bus waveforms | Graphs display threshold-decoded bus runs in serialized member order. Bits between the thresholds display `?`. Clicking a lane moves the same cursor used by the individual traces. |

`python3 -B tools/dynamic-reference/generate.py --trace-only` regenerates just the diagnostic fixture from the pinned C runner. The adapter sets the trace coordinate to (20, 0) for wire cell c0002 and saves every 73rd row of its 2,400-step trace. The CLI test compares all 18 columns at the precision of the C text export. The earlier phase-sensitive demultiplexer result remains the same.

Native X11 checks covered opening a circuit by path, confirming that an unsaved-change prompt blocks replacement, cancelling it, saving as a new path, modifying a drawing label, rendering a graph with a bus lane, and selecting c0002 for an energy run and exporting 5,000 diagnostic rows. The headless C parser accepted a GUI-saved drawing and retained the label and applied phases when resaving. WeasyPrint converted an actual exported page to a one-page A4 landscape PDF with the expected label, cell roles and clock-region caption.

**External verification still open.** Wayland, host toolkit Browse integration, browser-specific print behavior and physical printer output need checks on a configured desktop. Published device-energy validation remains separate from the numerical parity suite.

## Native substrate checkpoint

`QCADSubstrate.c`, `QCADStretchyObject.c` and `QCADDesignObject.c` define the type-0 substrate layer records at authoritative commit `3bc90302bddacebfff838c74fb91cc56500387ea`. The substrate implementation matches the pinned C build fork. Its serializer writes a nested geometry parent and a separate `grid_spacing` field. C limits that spacing to 1–100 nm on load, snaps relative to the bounding-box origin, and rejects overlapping substrates on the same layer.

Rust now edits these native records in place. The GUI Drawing panel supports placement, resizing, spacing, deletion, undo and redo. Its existing snap-grid selector updates after substrate edits. CLI annotation operations accept `--grid-spacing NM`. Existing numeric formatting, line endings, opaque fields and nested records survive unrelated edits. Original margins and substrate-print behavior are outside this checkpoint.

The editor regression uses the checked-in legacy demux fixture with CRLF and an opaque nested record and asserts all expected bytes. The CLI regression covers creation, editing and deletion. The GUI regression exercises the update control and observes grid changes through undo and redo. A headless `open_project_file` / `create_file` round-trip using the pinned C fork preserved the edited substrate and all inspected cells in upstream `USE_charac_wire.qca`. The full GUI-feature suite and warning-denied Clippy passed.

Remaining drawing-object work includes the persistent Distance tool's `QCADRuler` record. Multi-page printing remains separate.

## Native ruler checkpoint

The upstream Distance tool stores a `QCADRuler` with nested `QCADStretchyObject` and `QCADDesignObject` records. Its serializer writes parent geometry, selection and color. It omits the runtime drag-side orientation, private ruler bounds, and generated tick labels. `QCADRuler.c` is byte-identical between authoritative commit `3bc90302bddacebfff838c74fb91cc56500387ea` and the pinned C build fork.

Rust creates rulers on Drawing layers and edits recognized top-level rulers in their existing layer. Bounds may have zero thickness along one axis. Edits preserve serialized color, opaque nested records, and unchanged lines. The Rust canvas rebuilds ticks on the long axis and uses the top or left side. It shows the measured length in nanometers. The Drawing panel provides bounds picking, update, deletion, undo and redo.

`tests/reference/ruler-c.qca` was emitted by the pinned C `open_project_file` and `create_file` functions after loading a Rust-created horizontal ruler on the wire fixture. A second C round-trip preserved the vertical ruler edited by the Rust CLI and all inspected cells. The editor regression checks exact no-op bytes and scoped geometry edits with CRLF and opaque children. The GUI-feature suite covers an aligned canvas pick and the add/update controls through undo and redo. The C check covered file interoperability. The original GTK ruler display after reopen was not exercised.

See [native print outlines](#native-print-outlines) for the ruler's print representation.

## Tiled print checkpoint

The pinned `print.c` fits a design into an N×M sheet grid with one scale, optionally centers it across the assembled sheets, and supports ordering across rows or down columns. Rust now offers those fit-to-grid settings in **File → Print-ready page** and via CLI. Each sheet clips the same vector drawing to its world-coordinate tile. The resulting page labels identify the sheet's position in the assembled drawing.

Rust uses the A4 or Letter printable area with its title band, default 12 mm margins, and padded drawing bounds. The legacy C compositor computes its bounds from the selected layer objects and prints native PostScript. The established single-page HTML path remains the default.

Automated tests cover fit and centering math, normal single-page export, deterministic oversized page boundaries and order, invalid page counts, and GUI export. An end-to-end WeasyPrint 70 check converted the example wire into one A4 page and an oversized wire into two A4 pages. The first oversized sheet contained input A, and the second contained output Y. The opposite labels were absent from each sheet.

### Fixed-scale pagination

Upstream `check_scale()` in `print_properties_dialog.c` divides each scaled extent by the corresponding printable dimension and rounds up. It exempts values within `1e-10` above an integer. Rust follows that count rule, with at least one sheet along each axis, and uses the existing browser-printable area and title band. The user-specified scale in paper millimeters per design nanometer stays constant across pages. Centering and ordering reuse the tiled compositor. The GUI exposes this via **Tile across sheets → Use fixed scale**. The CLI option is `--scale`, exclusive with `--pages`.

Tests cover exact and near-integer boundaries, small designs, an oversized design, invalid values, page-limit errors, centering and GUI export. WeasyPrint converted the normal wire and a wire extended to 630 nm of padded width at `--scale 1` into one and four A4 sheets, respectively. In the oversized output, input A appeared on sheet one and output Y on sheet four.

### Custom print margins

`QCADPrintDialog.c` and `print.c` are byte-identical between authoritative commit `3bc90302bddacebfff838c74fb91cc56500387ea` and the pinned C build fork. The C dialog converts its four edge values to PostScript points. The compositor subtracts opposing margins from the oriented sheet dimensions and uses those dimensions for fit, tile offsets and clipping. Rust uses the same edge geometry with millimeter inputs and CSS page margins. Rust retains its 12 mm title band and rejects invalid settings. The C dialog automatically adjusts margins to keep at least 72 pt between opposing edges.

CLI regressions cover asymmetric fit and fixed-scale tile sizes and origins, malformed values, and margins that consume the drawing area. An egui regression edits a margin through the dialog and verifies the resulting pagination. All 12 combinations of paper, orientation and print mode with default margins matched the preceding checkpoint byte for byte on the wire fixture. With margins of 20, 25, 15 and 35 mm in top/right/bottom/left order, WeasyPrint converted the normal wire to one A4 sheet and the oversized fixed-scale wire to five A4 sheets. The PDF title began 35 mm from the left edge. Input A appeared on the first oversized sheet and output Y on the fifth.

### Print layer selection

In `print_properties_dialog.c`, the C dialog initializes checked layers from active or visible status and keeps a per-layer print flag across dialog openings. The final compositor in `print.c` uses the same selection flags to union layer extents and to place objects on sheets. The dialog's scale estimate uses maximum individual selected layer dimensions. Rust computes the page layout from the union of printable objects on checked layers, including gaps between those layers, and starts each dialog with the current visible layers checked. The compared C sources, including `objects/QCADLayer.c`, are byte-identical between the authoritative commit and pinned build fork.

The GUI and CLI can explicitly include hidden layers for an export. Layer choices apply to cells, drawing labels, clock regions, substrates and rulers. The exporter retains its padding and title band. A selection with no printable objects reports an error.

The CLI regression loads a multi-layer file containing a distant cell layer and hidden drawing layer. It verifies the default selection, explicit inclusion of the hidden drawing, and bounds and page counts after filtering. The egui regression unchecks a distant layer in the actual print dialog. On a separate two-layer wire, WeasyPrint produced four A4 sheets with the distant layer and one without it. Text extraction confirmed the distant label was excluded and the wire labels remained. The default one-page and fixed-scale exports for the unmodified wire matched the previous checkpoint byte for byte.

### Native print outlines

`QCADSubstrate.c` and `QCADRuler.c` are byte-identical between authoritative commit `3bc90302bddacebfff838c74fb91cc56500387ea` and the pinned C build fork. Their PostScript routines draw the saved bounding rectangles. The substrate uses the default black ink and omits the snap grid. The ruler clips its stroke to its own rectangle and uses the saved color. Ruler ticks and labels belong to the canvas. Both routines respect the compositor's physical stroke width, capped at 1 pt and skipped at or below 0.1 pt.

The Rust exporter includes these objects in the bounds for their selected layers, even at scales where the outline disappears. A ruler with zero thickness prints as a thin SVG line. In a Ghostscript raster check, the original PostScript procedure painted a one-pixel trace for the equivalent degenerate clip. Monochrome uses the established Rust dark ink. The C ruler routine derives its gray level from the stored blue channel.

The CLI regression uses the C-resaved ruler fixture, checks both objects independently through layer selection, and exercises two-sheet pagination, low scale and an axis-aligned ruler. Raster checks on WeasyPrint PDFs confirmed the substrate outline, the ruler on both sheets, and the axis-aligned line. The plain wire's single-page and fixed-scale output matched the prior checkpoint byte for byte.

### Custom paper dimensions

The pinned C `QCADPrintDialog.c` stores custom width and height in its current display units, converts both to points for output, and exchanges them when the orientation changes. Margins remain assigned to the same edges of the oriented sheet. The Rust controls accept width and height in millimeters before rotation and exchange them for landscape. The exporter sets the oriented dimensions in CSS and uses those same dimensions for fitting and fixed-scale tiling. Dimensions must leave positive drawing area after margins and the title band. The C dialog adjusts competing margins automatically, while Rust reports an error.

The CLI and egui regressions exercise custom dimensions and fixed-scale counts. The CLI also checks asymmetric margins, landscape and invalid values. WeasyPrint and Poppler verified the MediaBox on all seven sheets of a 140.5 × 240.5 mm PDF and all four sheets of its landscape counterpart. The A4 and Letter wire exports matched the prior build byte for byte across both orientations and all three layout modes.

### Paper presets and input units

The GUI and CLI expose all 23 named sizes from `QCADPrintDialog.c`. The table stores the original dimensions in points and the Rust preset definitions convert them to millimeters. Ledger retains its wider first dimension. A4 keeps the existing nominal 210 × 297 mm size, within 0.005 pt of the C table's rounded point values. Letter keeps 215.9 × 279.4 mm. The GUI and CLI accept the C dialog's centimeters, inches, and points alongside millimeters. These units affect input dimensions and margins. The export continues to lay out the sheet in millimeters.

The CLI tests cover C dimensions for Ledger and A5, Ledger rotation, and identical output from equivalent input in all four units. The egui test selects Legal and edits the left margin in inches before exporting at a fixed scale. A direct comparison checked the PostScript page size for every preset against the C table. Ghostscript and WeasyPrint respectively verified one-page Ledger and A5 PDFs with the expected MediaBoxes.

### Native PostScript

The original `print.c` emits document and page comments, object-specific PostScript, and a margin clip for each sheet. Its `print_util.c` can send that stream to a file or a print command. Rust's CLI writes a native Level 2 vector document to a file. It shares printable geometry, layer selection, page order, fit and fixed scale with the HTML exporter. The PostScript uses the Rust drawing styles and page captions, applies a sheet clip, and sets the physical paper size through `setpagedevice`.

The CLI regression checks deterministic output, shared tile count, page size, layer filtering and escaped text. Ghostscript rendered a custom landscape wire export into four pages with the expected MediaBox and with A and Y on the first and fourth sheets. A two-page A4 export also rendered the substrate, the ruler across the page boundary, a clock region and a drawing label. The default HTML exports for the wire, ruler and demux matched the prior build byte for byte.

PostScript text uses Helvetica with Latin-1 encoding and replaces unsupported characters with `?`. The GUI offers both formats in **File → Print-ready page** and defaults to HTML. The format choice updates the filename suffix, and the dialog checks the actual destination before allowing an overwrite. Both formats receive the full dialog layout options. The GUI regression covers suffix changes, format mismatch, extension completion, overwrite confirmation and fixed-scale pagination with a custom margin. Ghostscript rendered the five-sheet A4 export produced by the GUI test, with A on the first sheet and Y on the last.

### Linux CLI queue submission

The C dialog defaults its editable printer command to `lpr`. The pinned `print_util.c` opens that string with `popen`, writes the same PostScript stream used for file export, and discards the close status. Rust keeps file export as the default and offers an explicit Linux CLI queue target. It generates the full PostScript document before starting the fixed `/usr/bin/lp` executable. Queue name and copy count are validated and passed as individual arguments. The document is sent on standard input, and Rust checks the write and exit status. `lp` supplies its own job ID and diagnostics. [CUPS lp manual](https://openprinting.github.io/cups/doc/man-lp.html)

The hermetic test exercises the CLI command handler and transport with an injected local executable. It compares the received document byte for byte with export, checks the argument list and default copy count, confirms invalid requests stop before transport, and covers process startup, partial input and nonzero exit failures. Development and verification did not contact a print service or submit a real job.

### Linux GUI queue submission

The GUI defaults to file export. Choosing a printer destination and clicking **Submit to printer** sends one copy to the named queue. A worker uses the same validated transport and PostScript layout as the CLI. The status bar reports a pending submission, queue acceptance, or failure with the CUPS diagnostic when available. The dialog blocks a second submission while the first is pending.

The egui regression uses a fake transport to exercise the explicit action, invalid names, the pending guard, shared layout, both outcomes, and the absence of a fallback file. A separate transport regression uses an isolated executable to check the arguments, bytes, and failure diagnostics. Development and verification did not contact a queue, printer, or print service.

GUI copy count, queue selection from discovered names, and non-Linux submission remain possible Rust extensions. Real-system checks still need to cover CUPS queue authorization, PostScript filter compatibility, and physical paper selection and scale.
