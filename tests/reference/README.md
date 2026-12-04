# Headless upstream C reference fixtures

These are **actual upstream C parser and bistable-engine results**, not Rust
exports and not a reimplementation of the C equations. This directory is separate
from the historical root CSV files, which are never regenerated or overwritten.
No upstream source or Rust source is edited by this infrastructure.

## Reproduce

Run from the repository root. Requires Python 3.9+, a GNU-compatible C compiler
available as `cc`, GNU-compatible section-GC linker, `pkg-config`, GLib and GObject
development headers/libraries, and libm. No GTK, display server, autotools build,
Rust executable, or network is needed for C reference generation. Initialize the
upstream submodule first if it is absent.

```sh
# Explicitly replace reference CSVs and their provenance after reviewing changes:
python3 tools/reference/regenerate.py --build-dir /tmp/qca-reference-generate

# Rebuild independently, run every circuit/mode three times, compare to fixtures:
python3 tools/reference/regenerate.py --check --build-dir /tmp/qca-reference-check

# Fast patch-guard, mapping, dimensions, finite-value and fixture hash tests:
python3 -m unittest discover -s tools/reference -p 'test_*.py' -v
```

Omit `--build-dir` to use an automatically deleted temporary directory. A retained
build directory contains separate `legacy` and `corrected` source copies, object
files and runners, compiler logs, labelled circuit copies, raw CSVs and per-run
logs. `environment.txt` records compiler and GLib/GObject versions. Compiler
failures return nonzero; inspect the corresponding mode's build log. Each runner
has a 120-second timeout. `--check` never writes the checked-in fixtures.

The standalone build interface is:

```sh
python3 tools/reference/build.py /tmp/qca-reference-build legacy
python3 tools/reference/build.py /tmp/qca-reference-build corrected
```

The runner positional interface is `runner circuit.qca options seed output.csv`.
For example, after regeneration (which prepares stable-ID-labelled copies):

```sh
/tmp/qca-reference-generate/legacy/runner \
  /tmp/qca-reference-generate/demux.qca tests/reference/bistable.options \
  123 /tmp/demux-c-raw.csv
```

## Configuration and integration contract

`bistable.options` is read by the **upstream options parser**. Both modes use:

- Exhaustive verification, 1280 samples, upstream input bit/bus traversal order.
- Randomization **FALSE**, animation **FALSE**; seeds 1, 1, 987654321.
- Convergence tolerance 0.001; radius 65 nm; relative permittivity 12.9.
- Clock high 9.8e-22 J, low 3.8e-23 J, shift 0 J, amplitude factor 2.
- Maximum 100 iterations/sample; layer separation 11.5 nm.

Results are `tests/reference/{wire,inverter,majority,demux}-c-{legacy,corrected}.csv`.
CSV schema: `sample`, input/output cell ID columns, then `clock0` through `clock3`.
Sample indices start at zero; polarization is dimensionless, clocks are joules.
Only input and output traces are exported, as provided by upstream. Numeric values
use 17 significant digits and the C locale. Regeneration canonicalizes column
order to serialized cell order, **not** bit significance or input/output grouping;
consumers must join columns by ID rather than position.

Rust cell IDs are **one-based** serialized cell order (`c0001`, etc.). The Python
adapter assigns these IDs as attached cell labels in generated circuit copies,
then the real C parser reads those labels and the engine returns them as trace
labels. Original circuits, cell ordering, geometry, charges, clock assignments,
roles and buses remain unchanged. Labels may already exist or be attached by the
adapter if missing. `provenance.json` records original labels, coordinates, roles,
and IDs for **every cell**, plus circuit/options/results SHA-256, upstream commit,
source/header and adapter hashes, build settings, and compiler/library versions.

`wire.qca` is a four-cell straight wire; `inverter.qca` is a minimal diagonally
coupled pair; `majority.qca` is a five-cell cross. All use 18 nm four-dot cells,
20 nm placement spacing, and clock zone zero. These minimal geometries are
numerical fixtures, not fabrication layouts. They derive from the geometry and
serialization in the repository's example wire. `demux.qca` is a byte copy of the
existing root demultiplexer circuit at fixture creation (27 cells). The historical
root CSVs have different provenance/settings and are not renamed as C references.

## Exactly what is patched

`build.py` copies the upstream source tree before patching; originals remain
untouched. It compiles the actual `fileio`, file buffering/tokenization helpers,
design, cell/layer/label/substrate/ruler object parsers, vector-table support,
simulation helpers, and bistable engine. It defines `STDIO_FILEIO`, **not**
`GTK_GUI`, and links GLib/GObject/libm. Unused entry points (including references
to other simulation engines) are discarded with function/data sections and linker
section GC. No parser, geometry, electrostatic interaction or waveform is stubbed.
The adapter registers upstream GObject types before opening a design; otherwise
the upstream name-based object factory silently drops unregistered object types.
Parser-reported input/output/total cell counts must match the serialized fixture.

Two exact, count-checked replacements are permitted; zero or multiple matches
abort the build rather than silently accepting upstream drift:

1. Both modes replace the commented initialization-shuffle condition immediately
   before its layer loop with the active condition. This makes randomization FALSE
   actually deterministic. Upstream already guards the later per-sample shuffle.
2. Only `corrected` accumulates convergence across cells using logical AND instead
   of overwriting the stability flag for each updated cell. `legacy` preserves that
   bug. The generated source copies and build logs remain available for audit.

No scientific equations/constants are changed. In particular, upstream clock
clamping, polarization approximations, interaction cutoff and update traversal
are retained. The corrected variant is explicitly **patched C**, not an assertion
that unmodified upstream uses corrected convergence.

## Verification and discrepancy investigation

Verified on Linux x86-64 with GCC 16.2.1 and GLib/GObject 2.90.1. Both fresh builds
passed all eight circuit/mode cases. Each case is run in three separate processes:
same seed twice and a different seed. Both **raw runner bytes** and canonical CSV
bytes must be identical. The independently rebuilt results must match committed
CSVs byte-for-byte, including provenance. Fast tests additionally reject malformed,
duplicate-column and non-finite waveforms and verify result hashes.

For independent Rust comparison, build the existing CLI and run (no Rust edits):

```sh
cargo build --bin qca
for name in wire inverter majority demux; do
  for mode in legacy corrected; do
    legacy=false
    if [ "$mode" = legacy ]; then legacy=true; fi
    target/debug/qca simulate tests/reference/$name.qca \
      --samples 1280 --randomize false --legacy-convergence "$legacy" \
      --output /tmp/$name-rust-$mode.csv
  done
done
```

Join by cell ID and sample. Use exact equality for input polarizations, absolute
clock tolerance around 1e-32 J and polarization tolerance around 1e-10 for these
fixtures (Rust's CSV writer prints fewer digits). Observed maximum full-waveform
absolute differences across **both matching modes**:

| Circuit | C/Rust polarization | C/Rust clock (J) | C legacy/corrected polarization |
| --- | ---: | ---: | ---: |
| wire | 6.98e-14 | 5.18e-35 | 0.00336928823 |
| inverter | 4.56e-14 | 5.18e-35 | 0 |
| majority | 1.45e-13 | 7.62e-35 | 0.000319009689 |
| demux | 6.84e-14 | 6.23e-35 | 0.23348130221 |

The convergence overwrite is the established cause of these **C mode** differences:
identical circuits/options, with only that replacement different. The inverter has
only one iterated output cell, so overwrite and accumulation are equivalent. The
remaining matched C/Rust differences are at floating-point/CSV precision scale;
there is no evidence here requiring altered physical equations. Comparing Rust's
corrected default to C's legacy mode would misleadingly look like a large physics
discrepancy. Initial-shuffle removal is essential to this controlled comparison.

## Portable read-only validation

From the repository root, run:

```sh
python3 tools/reference/regenerate.py --check
python3 tools/reference/regenerate.py --portable-check
python3 -m unittest discover -s tools/reference -p 'test_*.py' -v
```

Strict `--check` is unchanged: generated CSV bytes and the complete provenance
must match exactly, including the recorded environment and result hashes.
The two check modes are mutually exclusive. Neither writes saved references or
provenance. Use `--build-dir` to retain fresh sources, binaries and diagnostics;
otherwise those artifacts live in a disposable temporary directory.

Portable checking also recompiles both C modes and requires same-machine raw
and canonical byte identity for all three runs (seeds 1, 1, 987654321). It first
independently verifies every saved CSV's SHA-256 against saved provenance. It
then compares generated canonical CSVs against saved CSVs with exact column
schema/order, row count and sample indices. Inputs are identified by cell mapping
role `QCAD_CELL_INPUT`, never by column position, and must match numerically
exactly. All values must be finite. Clocks use absolute tolerance 1e-32 J and
relative tolerance 1e-12; outputs use absolute 1e-10 and relative 1e-10.
The acceptance bound is `abs + rel * max(abs(saved), abs(generated))`.
Failures report circuit/mode, sample, column, both values, absolute error and bound.

Portable provenance comparison ignores only the recorded toolchain environment
and generated result hashes. Source hashes (including adapter/test sources),
upstream revision, circuit/options hashes, cell mappings, build flags and all
other metadata must still match. Saved result hashes are not ignored for saved
file integrity. Source changes require deliberate manifest regeneration, not a
portable-check bypass. Portable acceptance is bounded numerical compatibility,
not cross-platform byte identity or general scientific validation.

## Limitations / validation roadmap

- The stored references use deterministic exhaustive **bistable** runs.
  The bistable runner also accepts an optional native vector table for
  diagnostics. Coherence and energy use the separate dynamic runner.
- Byte identity is verified on the recorded toolchain; cross-libm/architecture or
  compiler versions can change rounding. Portable checking permits only the
  documented numerical differences and environment/result-hash differences.
  Scientific provenance changes still require deliberate regeneration/review.
- The runner preserves upstream iteration-cap behavior and does not expose a
  per-sample convergence diagnostic or internal-cell traces. Finite output and
  repeatability are not proof of convergence or scientific correctness. The
  independent Rust runs reported zero unconverged samples in all eight cases.
- This is not broad scientific parity across arbitrary multilayer circuits,
  buses, rotated cells, vector schedules or marginal/metastable designs. The
  checked-in waveform fixtures use single cell layers. In the C bistable
  coupling calculation, the integer argument is the layer index difference.
  It is multiplied by the configured floating-point spacing in nanometers.
- Upstream deprecation and pointer-width diagnostic warnings remain visible in
  build logs; no compatibility/warning patches are silently applied to upstream.

### Multilayer smoke check

The smallest bundled example with multiple populated cell layers,
`circuits/USE_charac_crossover.qca`, has 27, 2, and 5 cells on its three cell
layers. The existing legacy runner and Rust CLI used the unchanged
`bistable.options` settings, including the 11.5 nm spacing and 65 nm radius,
with randomization off and seed 123. To repeat, prepare the circuit with
`regenerate.labelled_copy`, run the legacy runner on that copy, and run
`qca simulate` on the same copy with `--samples 1280 --randomize false
--legacy-convergence true --seed 123 --layer-separation 11.5` and the remaining
bistable defaults. Compare by ID using `canonical_csv` and `portable_compare`.
All 1,280 samples passed the existing tolerances. Inputs matched exactly.
Maximum absolute errors were 1.07e-13 in output polarization and 6.23e-35 J
on the clocks. This checks waveform agreement on one fixture without a
functional crossover truth-table check.
- Full-waveform numerical tolerances are separate from the strict C reference
  byte-regeneration check. The Rust regression suite and CI exercise the stored
  references and the commands above.
- Do not treat this bounded validation as authorization to begin coherence work.

### Independent crossover hold check

The straight-through expectation from the fixture's pin positions is
`Y1 = a` across the horizontal wire and `Y2 = b` down the vertical wire.
The following explicit input table tests that expectation separately from
the exhaustive C waveform comparison:

```csv
c0001,c0013,c0021,c0022
0,0,0,0
0,1,0,1
1,0,1,0
1,1,1,1
```

Run `qca simulate` on the unedited crossover with `--engine bistable
--samples 1280 --randomize false --legacy-convergence true
--layer-separation 11.5 --truth-table crossover-truth.csv --cycles 4
--verify-phase 0.125 --threshold 0.5 --output crossover-verified.csv`.
The phase samples clock zone 2 on its low hold plateau in the last cycle of
each vector. The verifier rejects row 1 at sample 250, where Y2 is
`+0.95424790` with expected bit 0. Omitting `--verify-phase` exports the
diagnostic waveform. The observed outputs are `01, 01, 10, 10` in row order,
and those bits hold at all 33 low-plateau samples in each final cycle.
Y2 therefore fails the straight-through expectation for two rows.

The pinned C runner reproduces the failure with the same explicit schedule.
Use the stable-ID-labelled circuit and pass a fifth argument after the
output path containing a native vector table. Write `%%VECTOR TABLE%%`,
the active mask `11`, and four consecutive copies of each input row
(`00`, `01`, `10`, `11`). C's bistable runner advances the clock once per
native row. The repeated vectors match Rust's four cycles per truth row.
Inputs match exactly across all 1,280 samples. The maximum absolute
differences are below `3.08e-13` for the outputs and `7.62e-35 J` for the
clocks. Both engines give the same four output pairs at hold.

To isolate the interference, translate the horizontal wire (cell layer 1,
`y=220 nm`) by `+1000 nm` along X in a disposable copy. This preserves the
geometry within each wire and places the two wires beyond the 65 nm
interaction radius. Under the same Rust input schedule, Y1 still follows
`a` and Y2 now follows inverted `b`, yielding `01, 00, 11, 10`. The
intervention identifies coupling between paths as the reason Y2 loses
independence from `a`. In the bundled design the layer-3 bridge center
`c0032` sits directly over horizontal cell `c0008` and their kink energy
at 11.5 nm layer spacing is approximately `-1.94e-23 J`.
The isolation check leaves the vertical polarity inversion as a separate
circuit design issue. The original fixture and simulator equations remain
the reference baseline.
