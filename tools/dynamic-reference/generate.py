"""Generate wire waveforms and full-cycle energy totals from the pinned C executable."""
from pathlib import Path
import csv
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "reference"))
from build import build, replace_once, ROOT, UPSTREAM
from regenerate import labelled_copy

def generate(directory):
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
    circuit = work / "wire.qca"
    labelled_copy(fixture / "wire.qca", circuit)
    for engine in ["coherence", "energy"]:
        for method in ["euler", "rk4"]:
            run = subprocess.run([exe, circuit, engine, method], cwd=work, capture_output=True, text=True, check=True, timeout=60)
            if "diverging" in run.stderr or "Total simulation time" not in run.stderr:
                raise RuntimeError(run.stderr)
            target = fixture / "dynamic" / f"wire-{engine}-{method}"
            data = run.stdout[run.stdout.index("sample,"):]
            assert len(data.splitlines()) == 2401
            target.with_suffix(".csv").write_text(data)
            if engine == "energy":
                series = [re.search(r"E_" + key + r"_total:\s*([^\n]+)", run.stderr)[1].split() for key in ["bath", "clk", "Error"]]
                assert len(series[0]) and len(set(map(len, series))) == 1
                with target.with_suffix(".energy.csv").open("w") as out:
                    writer = csv.writer(out, lineterminator="\n")
                    writer.writerow(["cycle", "bath_eV", "clock_eV", "balance_eV"])
                    for cycle, values in enumerate(zip(*series), 2):
                        writer.writerow([cycle, *values])

if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        generate(directory)
