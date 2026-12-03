"""Generate dynamic waveforms, cycle totals, or selected-cell diagnostics from pinned C."""
from pathlib import Path
import argparse
import csv
import os
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "reference"))
from build import build, replace_once, ROOT, UPSTREAM
from regenerate import labelled_copy

def generate(directory, trace_only=False):
    fixture = ROOT / "tests/reference"
    work = Path(directory)
    binary = build(work, "legacy")
    src = binary.parent / "src"
    objects = [p for p in binary.parent.glob("*.o") if p.stem != "runner"]
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "glib-2.0", "gobject-2.0"], text=True).split()
    for name in ["coherence_vector", "coherence_vector_energy", "runner"]:
        source = HERE / "runner.c" if name == "runner" else src / (name + ".c")
        if name != "runner":
            source.write_text(replace_once(source.read_text(), "  // for each layer ...\n  for (Nix", "  if (options->randomize_cells)\n  for (Nix"))
        obj = work / (name + ".o")
        subprocess.run(["cc", "-std=gnu99", "-O2", "-ffunction-sections", "-fdata-sections", "-DSTDIO_FILEIO", "-I"+str(src), *flags, "-c", source, "-o", obj], check=True)
        objects.append(obj)
    exe = work / "dynamic-runner"
    subprocess.run(["cc", "-Wl,--gc-sections", *objects, *flags, "-lm", "-o", exe], check=True)
    capture_diagnostic(exe, work, fixture)
    if trace_only:
        return exe
    capture(exe, work, fixture)
    circuit = work / "vector-majority.qca"
    labelled_copy(fixture / "majority.qca", circuit)
    vectors = fixture / "dynamic/majority.vt"
    run = subprocess.run([exe, circuit, "coherence", "euler", vectors], cwd=work,
                         capture_output=True, text=True, check=True, timeout=60)
    if "diverging" in run.stderr or "Total simulation time" not in run.stderr:
        raise RuntimeError(run.stderr)
    (fixture / "dynamic/majority-vector-coherence.csv").write_text(run.stdout[run.stdout.index("sample,"):])
    source = src / "coherence_vector_energy.c"
    code = source.read_text()
    code = replace_once(code, "dim_x = (rcWorld.cxWorld / CELL_DIST) + 2;", """dim_x = 1;
  for (k = 0; k < number_of_cell_layers; k++)
    dim_x = MAX(dim_x, number_of_cells_in_layer[k] + 1);""")
    code = replace_once(code, "dim_y = (rcWorld.cyWorld / CELL_DIST) + 2;", "dim_y = 2;")
    code = replace_once(code, "sort_x = 1+(QCAD_DESIGN_OBJECT(sorted_cells[k][c])->x - x_min) / CELL_DIST;", "sort_x = c + 1;")
    code = replace_once(code, "sort_y = 1+(QCAD_DESIGN_OBJECT(sorted_cells[k][c])->y - y_min) / CELL_DIST;", "sort_y = 1;")
    source.write_text(code)
    obj = work / "coherence_vector_energy.o"
    subprocess.run(["cc", "-std=gnu99", "-O2", "-ffunction-sections", "-fdata-sections", "-DSTDIO_FILEIO", "-I"+str(src), *flags, "-c", source, "-o", obj], check=True)
    subprocess.run(["cc", "-Wl,--gc-sections", *objects, *flags, "-lm", "-o", exe], check=True)
    capture(exe, work, fixture, corrected=True)
    return exe



def capture_diagnostic(exe, work, fixture):
    circuit = work / "wire.qca"
    labelled_copy(fixture / "wire.qca", circuit)
    subprocess.run([exe, circuit, "energy", "euler"], cwd=work, check=True,
                   env={**os.environ, "QCA_REFERENCE_TRACE": "1"},
                   capture_output=True, timeout=60)
    rows = (work / "QCADesignerE_Diss.trace").read_text().splitlines()
    if len(rows) != 2400 or any(len(row.split()) != 18 for row in rows):
        raise RuntimeError("unexpected C dissipation trace shape")
    output = fixture / "dynamic/wire-cell-2-dissipation.tsv"
    output.write_text("".join("\t".join(row.split()) + "\n" for row in rows[::73]))

def capture(exe, work, fixture, corrected=False):
    for name in ("wire", "inverter", "majority", "demux"):
        if corrected and name != "demux":
            continue
        circuit = work / (name + ".qca")
        labelled_copy(fixture / (name + ".qca"), circuit)
        methods = ("euler", "rk4") if name == "wire" else ("euler",)
        for engine in ("coherence", "energy"):
            if corrected and engine != "energy":
                continue
            for method in methods:
                run = subprocess.run([exe, circuit, engine, method], cwd=work, capture_output=True, text=True, timeout=60)
                if run.returncode or "diverging" in run.stderr or "Total simulation time" not in run.stderr:
                    raise RuntimeError(f"{name}/{engine}/{method}: {run.returncode}\n{run.stderr}")
                suffix = "-all-cells" if corrected else ""
                target = fixture / "dynamic" / f"{name}-{engine}-{method}{suffix}"
                data = run.stdout[run.stdout.index("sample,"):]
                assert len(data.splitlines()) == 2401
                if corrected:
                    original = fixture / "dynamic" / f"{name}-{engine}-{method}.csv"
                    if original.read_text() != data:
                        raise RuntimeError("energy reporting patch changed the waveform")
                else:
                    target.with_suffix(".csv").write_text(data)
                if engine == "energy":
                    series = [re.search(r"E_" + key + r"_total:\s*([^\n]+)", run.stderr)[1].split() for key in ("bath", "clk", "Error")]
                    assert len(series[0]) and len(set(map(len, series))) == 1
                    with target.with_suffix(".energy.csv").open("w") as out:
                        writer = csv.writer(out, lineterminator="\n")
                        writer.writerow(["cycle", "bath_eV", "clock_eV", "balance_eV"])
                        for cycle, values in enumerate(zip(*series), 2):
                            writer.writerow([cycle, *values])

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trace-only", action="store_true", help="generate only the selected-cell diagnostic fixture")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        generate(directory, args.trace_only)
