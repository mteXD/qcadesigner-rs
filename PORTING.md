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
