use qcadesigner_rs::{
    experiment::{Sweep, TruthTable, Verification},
    legacy::Design,
    sim::{self, Config, Inputs},
    Result,
};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, BufWriter, Write},
};
const HELP: &str = r#"QCADesigner-RS experimental CLI
qca inspect CIRCUIT.qca
qca move CIRCUIT.qca --cell c0001 --dx 2.5 --dy -1 --output modified.qca
qca simulate CIRCUIT.qca --output traces.csv [--samples 12800] [--truth-table truth.csv --cycles 4]
qca experiment CIRCUIT.qca --cells c0002,c0003 --radius 5 --step 1 --truth-table truth.csv --cycles 4 --phase 0.5 --output experiment.csv
Simulation options: --samples, --tolerance, --radius-of-effect, --epsilon-r, --clock-high, --clock-low,
  --clock-shift, --amplitude, --max-iterations, --layer-separation, --seed, --randomize true|false,
  --legacy-convergence true|false.
Experiments: one selected cell at a time, circular Cartesian grid, --max-cases (default 1000),
  --threshold (default 0.5). Explicit --cycles and --phase are mandatory; validate them for your circuit.
Only the bistable engine is implemented. See README for scientific limitations."#;
fn opt(args: &[String]) -> Result<BTreeMap<String, String>> {
    let mut m = BTreeMap::new();
    for a in args.chunks(2) {
        if a.len() != 2 || !a[0].starts_with("--") {
            return Err("expected --option value".into());
        }
        if m.insert(a[0][2..].to_owned(), a[1].clone()).is_some() {
            return Err(format!("duplicate option {}", a[0]));
        }
    }
    Ok(m)
}
fn req(m: &BTreeMap<String, String>, k: &str) -> Result<String> {
    m.get(k).cloned().ok_or_else(|| format!("missing --{k}"))
}
fn parse<T: std::str::FromStr>(m: &BTreeMap<String, String>, k: &str, default: T) -> Result<T> {
    match m.get(k) {
        Some(v) => v.parse().map_err(|_| format!("invalid --{k}: {v}")),
        None => Ok(default),
    }
}
fn id(s: &str) -> Result<usize> {
    s.trim()
        .strip_prefix('c')
        .unwrap_or(s.trim())
        .parse()
        .map_err(|_| format!("invalid cell ID {s}"))
}
fn config(m: &BTreeMap<String, String>) -> Result<Config> {
    let d = Config::default();
    Ok(Config {
        samples: parse(m, "samples", d.samples)?,
        tolerance: parse(m, "tolerance", d.tolerance)?,
        radius: parse(m, "radius-of-effect", d.radius)?,
        epsilon_r: parse(m, "epsilon-r", d.epsilon_r)?,
        clock_high: parse(m, "clock-high", d.clock_high)?,
        clock_low: parse(m, "clock-low", d.clock_low)?,
        clock_shift: parse(m, "clock-shift", d.clock_shift)?,
        amplitude: parse(m, "amplitude", d.amplitude)?,
        max_iterations: parse(m, "max-iterations", d.max_iterations)?,
        layer_separation: parse(m, "layer-separation", d.layer_separation)?,
        randomize: parse(m, "randomize", d.randomize)?,
        seed: parse(m, "seed", d.seed)?,
        legacy_convergence: parse(m, "legacy-convergence", d.legacy_convergence)?,
    })
}
fn run() -> Result<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if a.is_empty() || a[0] == "--help" || a[0] == "help" {
        println!("{HELP}");
        return Ok(());
    }
    if a.len() < 2 {
        return Err("missing circuit path".into());
    }
    let mut d = Design::load(&a[1])?;
    let m = opt(&a[2..])?;
    let mut allowed = vec![];
    if matches!(a[0].as_str(), "simulate" | "experiment") {
        allowed.extend([
            "samples",
            "tolerance",
            "radius-of-effect",
            "epsilon-r",
            "clock-high",
            "clock-low",
            "clock-shift",
            "amplitude",
            "max-iterations",
            "layer-separation",
            "seed",
            "randomize",
            "legacy-convergence",
            "output",
            "truth-table",
            "cycles",
            "engine",
        ]);
    }
    match a[0].as_str() {
        "inspect" => {}
        "move" => allowed.extend(["cell", "dx", "dy", "output"]),
        "simulate" => {}
        "experiment" => {
            allowed.extend(["cells", "radius", "step", "phase", "threshold", "max-cases"])
        }
        _ => return Err("unknown command; see --help".into()),
    }
    for k in m.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(format!("unknown option --{k}"));
        }
    }
    if m.get("engine").is_some_and(|e| e != "bistable") {
        return Err("only bistable is implemented".into());
    }
    match a[0].as_str() {
        "inspect" => {
            println!("ID\tlayer\tx_nm\ty_nm\tclock\tfunction\tlabel");
            for c in &d.cells {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{:?}\t{}",
                    c.identifier(),
                    c.layer + 1,
                    c.x,
                    c.y,
                    c.clock,
                    c.function,
                    c.label
                );
            }
        }
        "move" => {
            let i = id(&req(&m, "cell")?)?;
            let dx = req(&m, "dx")?.parse().map_err(|_| "invalid dx")?;
            let dy = req(&m, "dy")?.parse().map_err(|_| "invalid dy")?;
            d.move_cell(i, dx, dy)?;
            let out = req(&m, "output")?;
            if std::path::Path::new(&out) == std::path::Path::new(&a[1]) {
                return Err("choose a different output file".into());
            }
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(out)
                .map_err(|e| e.to_string())?;
            file.write_all(d.text().as_bytes())
                .map_err(|e| e.to_string())?;
        }
        "simulate" => {
            let c = config(&m)?;
            let inputs = if let Some(p) = m.get("truth-table") {
                let t = TruthTable::parse(&d, &fs::read_to_string(p).map_err(|e| e.to_string())?)?;
                Inputs::Vectors {
                    rows: t.inputs,
                    cycles_per_row: parse(&m, "cycles", 1)?,
                }
            } else {
                Inputs::Exhaustive
            };
            let s = sim::simulate(&d, &c, &inputs, None, |_| {})?;
            let path = req(&m, "output")?;
            s.write_csv(BufWriter::new(
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|e| e.to_string())?,
            ))?;
            eprintln!("{} samples; {} unconverged", s.samples, s.unconverged);
        }
        "experiment" => {
            let c = config(&m)?;
            let t = TruthTable::parse(
                &d,
                &fs::read_to_string(req(&m, "truth-table")?).map_err(|e| e.to_string())?,
            )?;
            let v = Verification {
                cycles_per_row: req(&m, "cycles")?.parse().map_err(|_| "invalid cycles")?,
                phase: req(&m, "phase")?.parse().map_err(|_| "invalid phase")?,
                threshold: parse(&m, "threshold", 0.5)?,
            };
            let sweep = Sweep {
                cells: req(&m, "cells")?
                    .split(',')
                    .map(id)
                    .collect::<Result<_>>()?,
                radius: parse(&m, "radius", 5.)?,
                step: parse(&m, "step", 1.)?,
                max_cases: parse(&m, "max-cases", 1000)?,
            };
            let n = sweep.offsets()?.len() * sweep.cells.len();
            eprintln!("{n} simulations plus baseline");
            let output = req(&m, "output")?;
            let f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)
                .map_err(|e| format!("cannot create new experiment output: {e}"))?;
            sweep.run(&d, &c, &t, &v, BufWriter::new(f))?;
        }
        _ => unreachable!(),
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Error: {e}");
        let _ = io::Write::flush(&mut io::stderr());
        std::process::exit(1);
    }
}
