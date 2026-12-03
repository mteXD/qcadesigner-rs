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

Independent truth checks are necessary even for exact C agreement. The checked-in historical demux rejects row D=1, S=0 at the documented hold phase. Keep the failing functional case and the passing waveform regression separately.

## Dynamic engine fixtures

Run `git submodule update --init`, then `python3 tools/dynamic-reference/generate.py` and `cargo test --test dynamics`. The generator builds the original engines using the checked-in submodule. Each generated copy guards the unconditional initial shuffle when randomization is disabled. Labels in a temporary wire copy identify cell IDs. The energy adapter reads only populated I/O traces because C allocates extra, empty output slots. Each run starts a fresh process. The source engines in the submodule match the authoritative revision byte-for-byte.

The single-layer, four-cell wire uses 2400 steps at 0.1 fs, 1 K, 1 fs relaxation, 80 nm radius and default clock rails. Energy fixtures use a Gaussian 40 fs clock and input period with a 10 fs slope; these accelerated timings exercise the integrator. Tests compare every input/output/clock sample for Euler and upstream's component-wise RK method. They separately compare per-cycle bath, clock and balance at the five significant digits printed by C. The signed energy balance is a numerical diagnostic. The fixtures establish bounded implementation agreement; they do not establish device accuracy.

## Current parity

| Workflow | Implemented and checked | Remaining limits |
|---|---|---|
| Bistable | Eight pinned C exhaustive cases in legacy and corrected convergence modes. Existing deterministic experiments and demux failure retained. | Seeded Rust and C use different RNGs. |
| Coherence and energy | Full 2,400-point waveforms against pinned C for wire, inverter, majority and demux with Euler. Wire also covers component RK4. Majority adds C native-vector agreement. | Sparse fixture coverage of multilayer structures, inactive inputs and clock shapes. No published device-energy benchmark or experimental validation. |
| Energy reporting | Five-significant-digit cycle comparisons for bath, clock and balance on all four circuits. The demux all-cell comparison uses the reporting-only C adjustment below. | Per-cell cycle CSV includes bath, clock, I/O, balance and whether the cell contributes to circuit totals. Upstream selected-cell time-series diagnostics and directional I/O remain open. |
| Independent logic | All three engines reproduce wire, inverter and majority truth tables at their tested hold phases. The historical demux still fails D=1, S=0 for Y0. | The short energy fixtures exercise numerical agreement with accelerated timings. Energy truth checks use 4 ps clocks, four cycles per explicit row, phase 0.75, and an absolute polarization threshold of 0.4. Complex timing remains open. |
| Legacy formats and buses | Lossless 2.x text edits, 1.x QCELL/QDOT import to 2.x, bus member remapping, native vector tables and legacy graph import/export. CLI opened 19/19 bundled example circuits. C read and rewrote a Rust graph that Rust reopened. | Opaque objects are preserved, with cell-focused rendering and editing. Non-UTF-8, proprietary binary formats, and C GUI interoperability across platforms remain unverified. |
| Rust GUI and CLI | Simulation, cancellation, vector editing, graph cursor and zoom, waveform/energy export, I/O charge preview, cell clipboard/rotation, layer insertion, rename, ordering and empty-layer removal, bus editing and cursor value decoding and scripted edits. Native X11 exercised an energy run, rendered a graph rewritten by C, and placed and saved a cell in a design then run through C. | Drawing and clock-region editing, print workflows, bus-transition waveform rendering, native file/discard dialogs and Wayland acceptance remain open. |

The coherence and energy initialization retains C's deterministic last-cell stability overwrite, initial driven-neighbor skip, and energy equilibrium initialization sign. The Rust iterator bounds the skip and returns a diagnostic if the bounded initial solve fails. The dynamic results cap records near 3,000 points and emit only recorded samples. Seeded shuffles, nonfinite/divergence errors, and per-process zero-mode state are explicit Rust behavior.

### Demux energy reporting

The original C reporting code puts each cell into one 20 nm bin per layer. The demux has multiple cells in some bins, and a later insertion replaces an earlier cell. Its cycle-2 bath energy is about 0.014558 eV in the original report and about 0.018145 eV with every simulated cell included. The fixture generator runs the original deterministic C adapter, then builds a separate generated copy with one reporting slot per cell. The integrator, energy terms and clock-cycle boundaries remain the same, and generation asserts byte-identical waveforms. The test compares Rust totals to that copy and separately preserves the observed original discrepancy. Neither report changes the demux truth-table result.

The source map also includes legacy graph conversion in `graph.rs` from `fileio.c`, native vector compatibility from `vector_table.c`, and bus behavior from `design.c`. [Original authors](licenses/QCADesignerE-AUTHORS) accompanies the upstream notices.

A scripted coherence run with majority inputs grouped in order c0003, c0001, then ungrouped c0002 agreed with the pinned C engine across all 2,400 samples. The largest input/output absolute difference was below `3e-13`; clock differences were below `8e-35 J`. The CLI regression also exercises a native active mask with an inactive input and checks graph bus membership after conversion.
