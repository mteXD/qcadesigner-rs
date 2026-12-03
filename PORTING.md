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
