use qcadesigner_rs::{
    coherence::{self, Clock, DiagnosticOptions, Dynamics, Method},
    experiment::{Sweep, TruthTable, Verification},
    legacy::{Design, VectorTable},
    sim::{self, Config, Inputs},
    Result,
};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, BufWriter, Write},
};
#[path = "qca/edit.rs"]
mod edit;
#[cfg(all(test, target_os = "linux"))]
#[path = "qca/printer_tests.rs"]
mod printer_tests;
const HELP: &str = r#"QCADesigner-RS experimental CLI
qca new --output empty.qca
qca edit CIRCUIT --op add|set|delete|rotate|copy|add-layer|move-layer|rename-layer|remove-empty-layer|add-bus|remove-bus --output NEW.qca
  add --layer 1 --x NM --y NM; set --cells ID,... [--clock 0..3 --role input|output|fixed|normal
  --label TEXT --polarization P --ignore-energy true|false]; delete --cells IDS; rotate --cells IDS --degrees N;
  copy --cells IDS --layer N --dx NM --dy NM; add-layer --name NAME; move-layer --layer N --to N;
  rename-layer --layer N --name NAME; remove-empty-layer --layer N;
  add-bus --name NAME --cells IDS (in bit order); remove-bus --name NAME.
qca graph-csv GRAPH --output traces.csv
qca inspect CIRCUIT.qca [--annotations true | --layers true]
qca print CIRCUIT.qca --output PAGE.html [--landscape true --monochrome true --letter true]
  On Linux, --printer QUEUE [--copies N] submits PostScript instead of writing a file.
  --format html|postscript selects the output format (default html).
  --paper NAME selects Letter, Legal, Ledger, 10x14, 11x17, A0–A10, or B0–B6 (default A4).
  --paper-size WIDTHxHEIGHT sets custom dimensions before landscape rotation.
  --margins TOP,RIGHT,BOTTOM,LEFT sets the four paper margins (default 12 mm each).
  --units mm|cm|in|pt applies to custom dimensions and margins (default mm).
  --layers 1,3 prints only those document layers (see inspect --layers true).
  --pages COLSxROWS or --scale MM_PER_NM tiles at a common scale.
  Tiled options: --page-order across|down --center true|false.
qca edit CIRCUIT --op add-annotation|set-annotation|remove-annotation|apply-region --output NEW.qca
  Add/set: --x NM --y NM --width NM --height NM, plus --label TEXT, --phase 0..3, --grid-spacing NM, or --ruler true.
  Set/remove/apply: --annotation N. Apply supports optional --layer N.
qca move CIRCUIT.qca --cell c0001 --dx 2.5 --dy -1 --output modified.qca
qca simulate CIRCUIT.qca --output traces.csv [--samples 12800] [--truth-table truth.csv --cycles 4]
qca experiment CIRCUIT.qca --cells c0002,c0003 --radius 5 --step 1 --truth-table truth.csv --cycles 4 --phase 0.5 --output experiment.csv
Simulation options: --samples, --tolerance, --radius-of-effect, --epsilon-r, --clock-high, --clock-low,
  --clock-shift, --amplitude, --max-iterations, --layer-separation, --seed, --randomize true|false,
  --legacy-convergence true|false.
Experiments: one selected cell at a time, circular Cartesian grid, --max-cases (default 1000),
  --threshold (default 0.5). Explicit --cycles and --phase are mandatory; validate them for your circuit.
simulate --engine bistable|coherence|energy; --vector-table FILE loads a native input mask and vectors.
simulate --format csv|qcad selects the waveform file format.
  --verify-phase FRACTION --truth-table TABLE --cycles N [--threshold 0.5] checks the last cycle of each row.
Coherence/energy: --duration SEC --time-step SEC --temperature K --relaxation SEC --method euler|rk4.
Energy: --energy-output FILE --cell-energy-output FILE --clock-period SEC --input-period SEC --slope-time SEC
  --trace-cell ID --diagnostic-output FILE [--diagnostic-stride 1] records selected-cell SI time series.
  --clock-type gaussian|cosine|ramp --zero-mode true|false. Energy CSV reports complete cycles in eV."#;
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
fn simulation_output_paths(m: &BTreeMap<String, String>) -> Result<()> {
    use std::{collections::HashSet, path::Path};
    let mut assigned = HashSet::new();
    req(m, "output")?;
    for key in [
        "output",
        "energy-output",
        "cell-energy-output",
        "diagnostic-output",
    ] {
        let Some(name) = m.get(key) else { continue };
        let path = Path::new(name);
        let file = path
            .file_name()
            .ok_or_else(|| format!("--{key} needs a filename"))?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = parent
            .canonicalize()
            .map_err(|e| format!("--{key} {name}: {e}"))?;
        let full = parent.join(file);
        if !assigned.insert(full.clone()) {
            return Err(format!("multiple outputs target {}", full.display()));
        }
        match full.symlink_metadata() {
            Ok(_) => return Err(format!("--{key} already exists: {name}")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("--{key} {name}: {e}")),
        }
    }
    Ok(())
}

fn run(
    a: &[String],
    submit_print: impl FnOnce(qcadesigner_rs::print::PrinterJob, &[u8]) -> Result<()>,
) -> Result<()> {
    if a.is_empty() || a[0] == "--help" || a[0] == "help" {
        println!("{HELP}");
        return Ok(());
    }
    if a[0] == "new" {
        let m = opt(&a[1..])?;
        if m.len() != 1 {
            return Err("new requires only --output".into());
        }
        return edit::write_new_design(&Design::empty(), &m);
    }
    if a.len() < 2 {
        return Err("missing circuit path".into());
    }
    let m = opt(&a[2..])?;
    if a[0] == "graph-csv" {
        if m.len() != 1 {
            return Err("graph-csv requires only --output FILE".into());
        }
        let graph = qcadesigner_rs::graph::Graph::parse(
            &fs::read_to_string(&a[1]).map_err(|e| e.to_string())?,
        )?;
        return graph.write_csv(BufWriter::new(
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(req(&m, "output")?)
                .map_err(|e| e.to_string())?,
        ));
    }
    let mut d = Design::load(&a[1])?;
    if a[0] == "print" {
        if m.keys().any(|k| {
            ![
                "output",
                "printer",
                "copies",
                "format",
                "landscape",
                "monochrome",
                "letter",
                "paper",
                "paper-size",
                "margins",
                "units",
                "layers",
                "pages",
                "scale",
                "page-order",
                "center",
            ]
            .contains(&k.as_str())
        }) {
            return Err("unknown print option".into());
        }
        let job = if let Some(queue) = m.get("printer") {
            if m.contains_key("output") {
                return Err("choose either --printer or --output".into());
            }
            let copies = parse(&m, "copies", std::num::NonZeroU16::MIN)?;
            Some(qcadesigner_rs::print::PrinterJob::new(queue, copies)?)
        } else {
            if m.contains_key("copies") {
                return Err("--copies requires --printer".into());
            }
            None
        };
        let format = m
            .get("format")
            .map(String::as_str)
            .unwrap_or(if job.is_some() { "postscript" } else { "html" });
        if job.is_some() && !matches!(format, "postscript" | "ps") {
            return Err("--printer requires PostScript output".into());
        }
        use qcadesigner_rs::print::{
            InputUnit, Margins, PageOrder, PaperPreset, TileSizing, Tiles,
        };
        let units = m.get("units").map(String::as_str).unwrap_or("mm");
        let unit = InputUnit::ALL
            .into_iter()
            .find(|unit| unit.symbol() == units)
            .ok_or("expected --units mm, cm, in, or pt")?;
        let mm = unit.mm_per_unit();
        let letter = parse(&m, "letter", false)?;
        let custom = m.get("paper-size");
        let paper_preset = match m.get("paper") {
            Some(_) if custom.is_some() || letter => {
                return Err("choose one of --paper, --paper-size, or --letter true".into());
            }
            Some(name) => Some(
                PaperPreset::ALL
                    .iter()
                    .copied()
                    .find(|paper| paper.name().eq_ignore_ascii_case(name.trim()))
                    .ok_or_else(|| format!("unknown paper preset {name:?}; see qca --help"))?,
            ),
            None => None,
        };
        let mut margins = Margins::default();
        if let Some(value) = m.get("margins") {
            let fields: Vec<_> = value.split(',').collect();
            let &[top, right, bottom, left] = fields.as_slice() else {
                return Err(format!(
                    "expected --margins TOP,RIGHT,BOTTOM,LEFT in {units}"
                ));
            };
            let margin = |edge, value: &str| {
                value
                    .trim()
                    .parse::<f64>()
                    .map(|value| value * mm)
                    .map_err(|_| format!("invalid {edge} print margin ({units}): {value}"))
            };
            margins = Margins {
                top: margin("top", top)?,
                right: margin("right", right)?,
                bottom: margin("bottom", bottom)?,
                left: margin("left", left)?,
            };
        }
        let sizing = match (m.get("pages"), m.get("scale")) {
            (Some(_), Some(_)) => return Err("choose either --pages or --scale".into()),
            (Some(pages), None) => {
                let (columns, rows) = pages.split_once('x').ok_or("expected --pages COLSxROWS")?;
                Some(TileSizing::Fit {
                    columns: columns.parse().map_err(|_| "invalid column count")?,
                    rows: rows.parse().map_err(|_| "invalid row count")?,
                })
            }
            (None, Some(_)) => Some(TileSizing::Fixed {
                mm_per_nm: parse(&m, "scale", 1.)?,
            }),
            (None, None) => None,
        };
        if sizing.is_none() && (m.contains_key("page-order") || m.contains_key("center")) {
            return Err("--page-order and --center require --pages or --scale".into());
        }
        let tiles = sizing
            .map(|sizing| {
                let order = match m.get("page-order").map(String::as_str).unwrap_or("across") {
                    "across" => PageOrder::Across,
                    "down" => PageOrder::Down,
                    _ => return Err("expected --page-order across or down".into()),
                };
                Ok::<_, String>(Tiles {
                    sizing,
                    center: parse(&m, "center", true)?,
                    order,
                })
            })
            .transpose()?;
        let options = qcadesigner_rs::print::Options {
            landscape: parse(&m, "landscape", false)?,
            monochrome: parse(&m, "monochrome", false)?,
            letter,
            paper_preset,
            custom_paper_mm: custom
                .map(|value| {
                    let error = || format!("expected --paper-size WIDTHxHEIGHT in {units}");
                    let (width, height) = value.split_once('x').ok_or_else(error)?;
                    Ok::<_, String>([
                        width.trim().parse::<f64>().map_err(|_| error())? * mm,
                        height.trim().parse::<f64>().map_err(|_| error())? * mm,
                    ])
                })
                .transpose()?,
            margins,
            tiles,
            layers: m
                .get("layers")
                .map(|value| {
                    value
                        .split(',')
                        .map(|id| {
                            id.trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|n| n.checked_sub(1))
                                .ok_or_else(|| format!("invalid print layer number {id:?}; expected a positive integer"))
                        })
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?,
        };
        let title = std::path::Path::new(&a[1])
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("QCA design");
        let mut page = Vec::new();
        match format {
            "html" => qcadesigner_rs::print::write_html(&d, title, options, &mut page)?,
            "postscript" | "ps" => {
                qcadesigner_rs::print::write_postscript(&d, title, options, &mut page)?
            }
            _ => return Err("expected --format html or postscript for print export".into()),
        }
        if let Some(job) = job {
            return submit_print(job, &page);
        }
        return fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(req(&m, "output")?)
            .and_then(|mut file| file.write_all(&page))
            .map_err(|e| e.to_string());
    }
    if a[0] == "edit" {
        return edit::run(&mut d, &m);
    }
    let engine = m.get("engine").map(String::as_str).unwrap_or("bistable");
    let dynamic = matches!(engine, "coherence" | "energy");
    if !dynamic && engine != "bistable" {
        return Err(format!("unknown engine {engine}"));
    }
    if dynamic && a[0] != "simulate" {
        return Err("dynamic engines currently require the simulate command".into());
    }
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
        "inspect" => allowed.extend(["annotations", "layers"]),
        "move" => allowed.extend(["cell", "dx", "dy", "output"]),
        "simulate" => {
            allowed.extend(["vector-table", "format", "verify-phase", "threshold"]);
            if dynamic {
                allowed.retain(|k| {
                    ![
                        "samples",
                        "tolerance",
                        "max-iterations",
                        "legacy-convergence",
                    ]
                    .contains(k)
                });
                allowed.extend([
                    "duration",
                    "time-step",
                    "temperature",
                    "relaxation",
                    "method",
                ]);
            }
            if engine == "energy" {
                allowed.retain(|k| *k != "amplitude");
                allowed.extend([
                    "energy-output",
                    "cell-energy-output",
                    "diagnostic-output",
                    "trace-cell",
                    "diagnostic-stride",
                    "clock-period",
                    "input-period",
                    "slope-time",
                    "clock-type",
                    "zero-mode",
                ]);
            }
        }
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

    match a[0].as_str() {
        "inspect" => {
            let annotations = parse(&m, "annotations", false)?;
            if parse(&m, "layers", false)? {
                if annotations {
                    return Err("choose either --layers or --annotations".into());
                }
                println!("print_layer\tvisible\tname");
                for (index, layer) in d.document_layers().iter().enumerate() {
                    println!("{}\t{}\t{}", index + 1, layer.visible, layer.name);
                }
                return Ok(());
            }
            if annotations {
                println!("annotation\tx_nm\ty_nm\twidth_nm\theight_nm\tkind");
                for (index, a) in d.annotations().iter().enumerate() {
                    let b = a.bounds;
                    println!(
                        "{}\t{}\t{}\t{}\t{}\t{:?}",
                        index + 1,
                        b.x,
                        b.y,
                        b.width,
                        b.height,
                        a.kind
                    );
                }
                return Ok(());
            }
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
            simulation_output_paths(&m)?;
            let mut c = config(&m)?;
            if dynamic && !m.contains_key("radius-of-effect") {
                c.radius = 80.;
            }
            if m.contains_key("truth-table") && m.contains_key("vector-table") {
                return Err("choose one input table".into());
            }
            let verify = m
                .get("verify-phase")
                .map(|phase| {
                    let verification = Verification {
                        phase: phase.parse().map_err(|_| "invalid --verify-phase")?,
                        cycles_per_row: req(&m, "cycles")?
                            .parse()
                            .map_err(|_| "invalid --cycles")?,
                        threshold: parse(&m, "threshold", 0.5)?,
                    };
                    verification.validate()?;
                    Ok::<_, String>(verification)
                })
                .transpose()?;
            if (verify.is_some() && !m.contains_key("truth-table"))
                || (m.contains_key("threshold") && verify.is_none())
            {
                return Err("--verify-phase requires --truth-table and --cycles. --threshold requires --verify-phase".into());
            }
            if engine == "energy" && verify.is_none() && m.contains_key("cycles") {
                return Err("energy determines its clock from --clock-period. Use --cycles with --verify-phase".into());
            }
            let mut truth = None;
            let graph_design = (m.get("format").is_some_and(|v| v == "qcad")).then(|| d.clone());
            let inputs = if let Some(path) = m.get("vector-table") {
                let table = VectorTable::parse(
                    &fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
                    d.io(qcadesigner_rs::legacy::Function::Input).len(),
                )?;
                let (copy, inputs) = table.prepare(&d, parse(&m, "cycles", 1)?)?;
                d = copy;
                inputs
            } else if let Some(p) = m.get("truth-table") {
                let t = TruthTable::parse(&d, &fs::read_to_string(p).map_err(|e| e.to_string())?)?;
                let inputs = Inputs::Vectors {
                    rows: t.inputs.clone(),
                    cycles_per_row: parse(&m, "cycles", 1)?,
                };
                truth = Some(t);
                inputs
            } else {
                Inputs::Exhaustive
            };
            let s = if dynamic {
                let mut opt = Dynamics::new(engine == "energy");
                opt.dt = parse(&m, "time-step", opt.dt)?;
                if m.contains_key("trace-cell")
                    || m.contains_key("diagnostic-output")
                    || m.contains_key("diagnostic-stride")
                {
                    req(&m, "diagnostic-output")?;
                    opt.diagnostic = Some(DiagnosticOptions {
                        cell: id(&req(&m, "trace-cell")?)?,
                        stride: parse(&m, "diagnostic-stride", 1)?,
                    });
                }

                opt.duration = parse(&m, "duration", opt.duration)?;
                opt.temperature = parse(&m, "temperature", opt.temperature)?;
                opt.relaxation = parse(&m, "relaxation", opt.relaxation)?;
                opt.period = parse(&m, "clock-period", opt.period)?;
                opt.input_period = parse(&m, "input-period", opt.input_period)?;
                opt.slope = parse(&m, "slope-time", opt.slope)?;
                opt.zero_mode = parse(&m, "zero-mode", opt.zero_mode)?;
                opt.clock = match m
                    .get("clock-type")
                    .map(String::as_str)
                    .unwrap_or("gaussian")
                {
                    "gaussian" => Clock::Gaussian,
                    "cosine" => Clock::Cosine,
                    "ramp" => Clock::Ramp,
                    v => return Err(format!("invalid clock type {v}")),
                };
                opt.method = match m.get("method").map(String::as_str).unwrap_or("euler") {
                    "euler" => Method::Euler,
                    "rk4" => Method::ComponentRk4,
                    v => return Err(format!("invalid integration method {v}")),
                };
                if let (true, Some(check), Some(table)) = (opt.energy, &verify, &truth) {
                    let duration =
                        opt.period * check.cycles_per_row as f64 * table.inputs.len() as f64;
                    if (opt.duration - duration).abs() > opt.dt / 2. {
                        return Err(format!("energy truth verification needs --duration {duration:.12e} for this clock period, cycle count and table"));
                    }
                }
                coherence::simulate(&d, &c, &opt, &inputs, None, |_| {})?
            } else {
                sim::simulate(&d, &c, &inputs, None, |_| {})?
            };
            if let (Some(check), Some(table)) = (verify, truth) {
                if s.unconverged > 0 {
                    return Err(format!(
                        "truth verification encountered {} unconverged samples",
                        s.unconverged
                    ));
                }
                if let Some(reason) = check.first_failure(&s, &table)? {
                    return Err(reason);
                }
                eprintln!("Verified {} truth-table rows", table.inputs.len());
            }
            let path = req(&m, "output")?;
            let format = m.get("format").map(String::as_str).unwrap_or("csv");
            if !matches!(format, "qcad" | "csv") {
                return Err(format!("unknown output format {format}"));
            }
            let file = BufWriter::new(
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|e| e.to_string())?,
            );
            if let Some(original) = graph_design {
                qcadesigner_rs::graph::Graph::from_simulation(&s, &original)?.write(file)?;
            } else {
                s.write_csv(file)?;
            }
            if let Some(info) = &s.dynamics {
                eprintln!(
                    "{} integration steps, {} samples, {} seconds per sample",
                    info.steps,
                    s.samples,
                    info.dt * info.stride as f64
                );
                for option in ["energy-output", "cell-energy-output"] {
                    if let Some(path) = m.get(option) {
                        let file = BufWriter::new(
                            fs::OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(path)
                                .map_err(|e| format!("{option} {path}: {e}"))?,
                        );
                        if option == "energy-output" {
                            info.write_energy(file)?;
                        } else {
                            info.write_cell_energy(file)?;
                        }
                    }
                }
                if let Some(trace) = &info.diagnostic {
                    let path = req(&m, "diagnostic-output")?;
                    let file = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&path)
                        .map_err(|e| format!("{path}: {e}"))?;
                    trace.write_csv(BufWriter::new(file))?;
                }
                if let Some(cycles) = &info.cycles {
                    eprintln!(
                        "{} complete energy cycles, bath sum {:.12e} J",
                        cycles.len(),
                        cycles.iter().map(|e| e.bath).sum::<f64>()
                    );
                }
            } else {
                eprintln!("{} samples; {} unconverged", s.samples, s.unconverged);
            }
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
    let args: Vec<_> = env::args().skip(1).collect();
    if let Err(e) = run(&args, |job, document| job.submit(document)) {
        eprintln!("Error: {e}");
        let _ = io::Write::flush(&mut io::stderr());
        std::process::exit(1);
    }
}
