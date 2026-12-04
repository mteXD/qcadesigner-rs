use qcadesigner_rs::regression::{compare, Category, Tolerance, Waveform};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "qca-cli-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qca"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn cli_deterministic_demux_matches_c_and_protects_results() {
    let scratch = Scratch::new();
    let path = scratch.0.join("result.csv");
    let output = path.to_str().unwrap();
    let args = [
        "simulate",
        "tests/reference/demux.qca",
        "--samples",
        "1280",
        "--randomize",
        "false",
        "--output",
        output,
    ];
    let run = cli(&args);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = fs::read(&path).unwrap();
    let actual = Waveform::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let reference = Waveform::parse(include_str!("reference/demux-c-corrected.csv")).unwrap();
    for (category, columns, tolerance) in [
        (
            Category::Inputs,
            vec!["c0013".into(), "c0014".into()],
            Tolerance::EXACT,
        ),
        (
            Category::Clocks,
            (0..4).map(|i| format!("clock{i}")).collect(),
            Tolerance {
                absolute: 1e-32,
                relative: 1e-12,
            },
        ),
        (
            Category::Outputs,
            vec!["c0004".into(), "c0027".into()],
            Tolerance {
                absolute: 1e-10,
                relative: 1e-10,
            },
        ),
    ] {
        compare(&reference, &actual, category, &columns, None, tolerance)
            .unwrap()
            .ensure_matches()
            .unwrap();
    }
    assert!(
        !cli(&args).status.success(),
        "CLI must refuse existing output"
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(cli(&["inspect", "examples/wire.qca"]).status.success());
    assert!(!cli(&[
        "simulate",
        "examples/wire.qca",
        "--samples",
        "0",
        "--output",
        scratch.0.join("invalid.csv").to_str().unwrap()
    ])
    .status
    .success());
}

#[test]
fn native_vectors_bus_edits_and_graph_roundtrip_through_cli() {
    let scratch = Scratch::new();
    let path = |name| scratch.0.join(name).to_str().unwrap().to_owned();
    let circuit = "tests/reference/majority.qca";
    let bus = path("bus.qca");
    let rotated = path("rotated.qca");
    let graph = path("waveforms.sim");
    let csv = path("waveforms.csv");
    let vt = path("input.vt");
    fs::write(&vt, "%%VECTOR TABLE%%\n# A B C\n101\n000\n101\n").unwrap();
    for args in [
        vec![
            "edit",
            circuit,
            "--op",
            "add-bus",
            "--name",
            "signals",
            "--cells",
            "c0003,c0001",
            "--output",
            &bus,
        ],
        vec![
            "edit",
            &bus,
            "--op",
            "rotate",
            "--cells",
            "c0002",
            "--degrees",
            "45",
            "--output",
            &rotated,
        ],
        vec![
            "simulate",
            &rotated,
            "--engine",
            "coherence",
            "--duration",
            "2.4e-13",
            "--vector-table",
            &vt,
            "--format",
            "qcad",
            "--output",
            &graph,
            "--randomize",
            "false",
        ],
        vec!["graph-csv", &graph, "--output", &csv],
    ] {
        let result = cli(&args);
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let contents = fs::read_to_string(&graph).unwrap();
    let parsed = qcadesigner_rs::graph::Graph::parse(&contents).unwrap();
    assert_eq!(parsed.traces.len(), 3);
    assert_eq!(
        parsed.bus_values(0, 0.5).unwrap(),
        vec![("signals".into(), "00".into())]
    );
    let lanes = parsed.bus_waveforms(0..2400, 0.5).unwrap();
    assert_eq!(
        lanes[0]
            .segments
            .iter()
            .map(|s| (s.samples.clone(), s.value.as_str()))
            .collect::<Vec<_>>(),
        [(0..1200, "00"), (1200..2400, "11")]
    );
    assert!(contents.contains("[BUS_DATA]\n1 0\n"));
    assert_eq!(fs::read_to_string(csv).unwrap().lines().count(), 2401);
}

#[test]
fn energy_outputs_list_excluded_cells_and_sum_included_cells() {
    let scratch = Scratch::new();
    let path = |name| scratch.0.join(name).to_string_lossy().into_owned();
    let edited = path("excluded.qca");
    let waveform = path("wave.csv");
    let total = path("total.csv");
    let cells = path("cells.csv");
    let change = cli(&[
        "edit",
        "tests/reference/wire.qca",
        "--op",
        "set",
        "--cells",
        "c0002",
        "--ignore-energy",
        "true",
        "--output",
        &edited,
    ]);
    assert!(
        change.status.success(),
        "{}",
        String::from_utf8_lossy(&change.stderr)
    );
    let run = cli(&[
        "simulate",
        &edited,
        "--engine",
        "energy",
        "--randomize",
        "false",
        "--duration",
        "2.4e-13",
        "--clock-period",
        "4e-14",
        "--input-period",
        "4e-14",
        "--slope-time",
        "1e-14",
        "--output",
        &waveform,
        "--energy-output",
        &total,
        "--cell-energy-output",
        &cells,
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let cells = fs::read_to_string(cells).unwrap();
    assert!(cells.contains("c0002,2,false"));
    assert!(cells.contains("c0004,2,true"));
    for row in fs::read_to_string(total).unwrap().lines().skip(1) {
        let fields: Vec<_> = row.split(',').collect();
        let bath: f64 = fields[1].parse().unwrap();
        let cell_sum: f64 = cells
            .lines()
            .skip(1)
            .filter_map(|row| {
                let fields_cell: Vec<_> = row.split(',').collect();
                (fields_cell[1] == fields[0] && fields_cell[2] == "true")
                    .then(|| fields_cell[3].parse::<f64>().unwrap())
            })
            .sum();
        assert!((bath - cell_sum).abs() < 1e-14);
    }
}

#[test]
fn cli_truth_verification_reports_real_demux_failure() {
    let scratch = Scratch::new();
    let output = scratch.0.join("failed.csv");
    let result = cli(&[
        "simulate",
        "circuit.qca",
        "--randomize",
        "false",
        "--truth-table",
        "demux-truth.csv",
        "--cycles",
        "4",
        "--verify-phase",
        "0.375",
        "--output",
        output.to_str().unwrap(),
    ]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr)
        .contains("truth row 3, sample 9100: c0004 expected 1"));
    assert!(!output.exists());
}

#[test]
fn drawing_and_clock_region_roundtrip_and_print() {
    let scratch = Scratch::new();
    let path = |name| scratch.0.join(name).to_string_lossy().into_owned();
    let label = path("label.qca");
    let region = path("region.qca");
    let applied = path("applied.qca");
    let page = path("print.html");
    for args in [
        vec![
            "edit",
            "tests/reference/wire.qca",
            "--op",
            "add-annotation",
            "--x",
            "-10",
            "--y",
            "-30",
            "--width",
            "70",
            "--height",
            "9",
            "--label",
            "<Test> & α",
            "--output",
            &label,
        ],
        vec![
            "edit",
            &label,
            "--op",
            "add-annotation",
            "--x",
            "18",
            "--y",
            "-10",
            "--width",
            "25",
            "--height",
            "20",
            "--phase",
            "2",
            "--output",
            &region,
        ],
        vec![
            "edit",
            &region,
            "--op",
            "apply-region",
            "--annotation",
            "2",
            "--layer",
            "1",
            "--output",
            &applied,
        ],
        vec![
            "print",
            &applied,
            "--landscape",
            "true",
            "--monochrome",
            "true",
            "--output",
            &page,
        ],
    ] {
        let output = cli(&args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let design = qcadesigner_rs::legacy::Design::load(applied).unwrap();
    assert_eq!(design.annotations().len(), 2);
    assert_eq!(
        design.cells.iter().map(|c| c.clock).collect::<Vec<_>>(),
        [0, 2, 2, 0]
    );
    let page = fs::read_to_string(page).unwrap();
    assert!(page.contains("&lt;Test&gt; &amp; α") && page.contains("size:A4 landscape"));
    assert!(page.contains("Phase 2") && page.contains("<circle"));
}

#[test]
fn selected_cell_diagnostics_agree_with_pinned_c() {
    let scratch = Scratch::new();
    let path = |name| scratch.0.join(name).to_string_lossy().into_owned();
    let diagnostic = path("cell.csv");
    let run = cli(&[
        "simulate",
        "tests/reference/wire.qca",
        "--engine",
        "energy",
        "--randomize",
        "false",
        "--duration",
        "2.4e-13",
        "--clock-period",
        "4e-14",
        "--input-period",
        "4e-14",
        "--slope-time",
        "1e-14",
        "--output",
        &path("wave.csv"),
        "--trace-cell",
        "c0002",
        "--diagnostic-stride",
        "73",
        "--diagnostic-output",
        &diagnostic,
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let data = fs::read_to_string(diagnostic).unwrap();
    let reference = include_str!("reference/dynamic/wire-cell-2-dissipation.tsv");
    assert_eq!(data.lines().count() - 1, reference.lines().count());
    for (sample, (rust, c)) in data.lines().skip(1).zip(reference.lines()).enumerate() {
        let mut rust = rust.split(',');
        assert_eq!(rust.next(), Some("c0002"));
        let cols: Vec<f64> = rust.map(|word| word.parse().unwrap()).collect();
        for (column, (r, c)) in cols.iter().zip(c.split_whitespace()).enumerate() {
            let c: f64 = c.parse().unwrap();
            let abs_tol = [
                1e-25, 1e-12, 1e-12, 1e-12, 1e-12, 1e-12, 1e-12, 1e-12, 1e-33, 1e-33, 1e-18, 1e-18,
                1e-18, 1e-33, 1e-12, 1e-12, 1e-12, 1e-33,
            ][column];
            assert!(
                (r - c).abs() <= abs_tol + 8e-7 * c.abs(),
                "sample {sample}, column {column}: Rust {r:e}, C {c:e}"
            );
        }
        assert_eq!(cols.len(), 20);
        assert!(cols[18].is_finite() && cols[19].is_finite());
    }
}

#[test]
fn diagnostic_destination_conflict_leaves_no_waveform_file() {
    let scratch = Scratch::new();
    let output = scratch.0.join("same.csv");
    let path = output.to_str().unwrap();
    let result = cli(&[
        "simulate",
        "tests/reference/wire.qca",
        "--engine",
        "energy",
        "--trace-cell",
        "c0002",
        "--output",
        path,
        "--diagnostic-output",
        path,
    ]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("multiple outputs target"));
    assert!(!output.exists());
}

#[test]
fn cli_substrate_add_edit_delete_preserves_cells() {
    let scratch = Scratch::new();
    let path = |name| scratch.0.join(name).to_str().unwrap().to_owned();
    let created = path("created.qca");
    let edited = path("edited.qca");
    let removed = path("removed.qca");
    for args in [
        vec![
            "edit",
            "tests/reference/wire.qca",
            "--op",
            "add-annotation",
            "--x",
            "-20",
            "--y",
            "-15",
            "--width",
            "100",
            "--height",
            "30",
            "--grid-spacing",
            "15",
            "--output",
            &created,
        ],
        vec![
            "edit",
            &created,
            "--op",
            "set-annotation",
            "--annotation",
            "1",
            "--x",
            "-10",
            "--y",
            "-15",
            "--width",
            "120",
            "--height",
            "30",
            "--grid-spacing",
            "25",
            "--output",
            &edited,
        ],
        vec![
            "edit",
            &edited,
            "--op",
            "remove-annotation",
            "--annotation",
            "1",
            "--output",
            &removed,
        ],
    ] {
        let result = cli(&args);
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let design = qcadesigner_rs::legacy::Design::load(&edited).unwrap();
    assert_eq!(design.substrate_grids().unwrap(), [(-10., -15., 25.)]);
    let removed = qcadesigner_rs::legacy::Design::load(&removed).unwrap();
    assert!(removed.substrate_grids().unwrap().is_empty());
    assert_eq!(removed.cells.len(), 4);
}

#[test]
fn cli_edits_native_ruler_fixture() {
    let scratch = Scratch::new();
    let path = scratch.0.join("vertical.qca");
    let output = path.to_str().unwrap();
    let result = cli(&[
        "edit",
        "tests/reference/ruler-c.qca",
        "--op",
        "set-annotation",
        "--annotation",
        "1",
        "--x",
        "75",
        "--y",
        "-20",
        "--width",
        "0",
        "--height",
        "100",
        "--output",
        output,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let design = qcadesigner_rs::legacy::Design::load(path).unwrap();
    let ruler = design.annotation(1).unwrap();
    assert!(matches!(
        ruler.kind,
        qcadesigner_rs::legacy::AnnotationKind::Ruler { .. }
    ));
    assert_eq!(
        (
            ruler.bounds.x,
            ruler.bounds.y,
            ruler.bounds.width,
            ruler.bounds.height
        ),
        (75., -20., 0., 100.)
    );
    assert_eq!(design.cells.len(), 4);
}

#[test]
fn print_tiles_preserve_default_and_split_an_oversized_design_deterministically() {
    fn views(html: &str) -> Vec<[f64; 4]> {
        html.match_indices("viewBox=\"")
            .map(|(i, tag)| {
                let value = html[i + tag.len()..].split('"').next().unwrap();
                value
                    .split_whitespace()
                    .map(|n| n.parse().unwrap())
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap()
            })
            .collect()
    }

    let scratch = Scratch::new();
    let path = |name| scratch.0.join(name).to_str().unwrap().to_owned();
    let design = path("long.qca");
    let single = path("single.html");
    let tiled = path("tiled.html");
    let repeat = path("repeat.html");
    let normal = "tests/reference/wire.qca";
    for args in [
        vec![
            "move", normal, "--cell", "c0004", "--dx", "540", "--dy", "0", "--output", &design,
        ],
        vec!["print", normal, "--output", &single],
        vec![
            "print",
            &design,
            "--pages",
            "2x2",
            "--page-order",
            "down",
            "--center",
            "false",
            "--output",
            &tiled,
        ],
        vec![
            "print",
            &design,
            "--pages",
            "2x2",
            "--page-order",
            "down",
            "--center",
            "false",
            "--output",
            &repeat,
        ],
    ] {
        let run = cli(&args);
        assert!(
            run.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }

    let single = fs::read_to_string(single).unwrap();
    assert_eq!(views(&single), vec![[-15., -24., 90., 48.]]);
    assert!(!single.contains("<section class=\"print-tile\""));
    let html = fs::read_to_string(tiled).unwrap();
    assert_eq!(html, fs::read_to_string(repeat).unwrap());
    assert_eq!(html.matches("overflow=\"hidden\"").count(), 4);
    let views = views(&html);
    assert_eq!(views.len(), 4);
    let [x, y, width, height] = views[0];
    assert_eq!((x, y, width), (-15., -24., 315.));
    assert!((height - width * 261. / 186.).abs() < 1e-10);
    assert_eq!(views[1], [x, y + height, width, height]);
    assert_eq!(views[2], [x + width, y, width, height]);
    assert_eq!(views[3], [x + width, y + height, width, height]);
    assert!(html.contains("Page 2/4 · Column 1, row 2"));

    let invalid = path("invalid.html");
    let run = cli(&["print", normal, "--pages", "65x1", "--output", &invalid]);
    assert!(!run.status.success());
    assert!(!std::path::Path::new(&invalid).exists());
}

#[test]
fn print_fixed_scale_derives_page_count_without_rescaling() {
    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let wire = "tests/reference/wire.qca";
    let oversized = path("oversized.qca");
    let run = cli(&[
        "move", wire, "--cell", "c0004", "--dx", "540", "--dy", "0", "--output", &oversized,
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );

    for (design, sheets) in [(wire, 1), (oversized.as_str(), 4)] {
        let output = path(&format!("fixed-{sheets}.html"));
        let run = cli(&[
            "print", design, "--scale", "1", "--center", "false", "--output", &output,
        ]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let html = fs::read_to_string(output).unwrap();
        assert_eq!(
            html.matches("<section class=\"print-tile\"").count(),
            sheets
        );
        for column in 0..sheets {
            let x = -15 + 186 * column as i32;
            assert!(html.contains(&format!("viewBox=\"{x} -24 186 261\"")));
        }
    }

    let centered = path("centered.html");
    let run = cli(&["print", wire, "--scale", "1", "--output", &centered]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(fs::read_to_string(centered)
        .unwrap()
        .contains("viewBox=\"-63 -130.5 186 261\""));

    for scale in ["0", "-1", "NaN", "inf", "200"] {
        let invalid = path("invalid.html");
        assert!(
            !cli(&["print", wire, "--scale", scale, "--output", &invalid])
                .status
                .success()
        );
        assert!(!std::path::Path::new(&invalid).exists());
    }
    let incompatible = path("incompatible.html");
    let result = cli(&[
        "print",
        wire,
        "--scale",
        "1",
        "--pages",
        "2x1",
        "--output",
        &incompatible,
    ]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("choose either --pages or --scale"));
}

#[test]
fn print_asymmetric_margins_resize_fit_and_fixed_tiles() {
    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let wire = "tests/reference/wire.qca";
    let oversized = path("oversized.qca");
    let run = cli(&[
        "move", wire, "--cell", "c0004", "--dx", "540", "--dy", "0", "--output", &oversized,
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );

    for (mode, setting, sheets, first_view, next_view) in [
        ("--scale", "1", 5, "-15 -24 150 250", "135 -24 150 250"),
        ("--pages", "2x1", 2, "-15 -24 315 525", "300 -24 315 525"),
    ] {
        let output = path(&format!("{mode}.html"));
        let run = cli(&[
            "print",
            &oversized,
            mode,
            setting,
            "--center",
            "false",
            "--margins",
            "20,25,15,35",
            "--output",
            &output,
        ]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let html = fs::read_to_string(output).unwrap();
        assert!(html.contains("margin:20mm 25mm 15mm 35mm"));
        assert!(html.contains("width:150mm;height:250mm"));
        assert_eq!(
            html.matches("<section class=\"print-tile\"").count(),
            sheets
        );
        for view in [first_view, next_view] {
            assert!(
                html.contains(&format!("viewBox=\"{view}\"")),
                "{mode}: {view}"
            );
        }
    }
}

#[test]
fn print_rejects_invalid_custom_margins_before_creating_output() {
    let scratch = Scratch::new();
    let output = scratch.0.join("invalid.html");
    for (margins, error) in [
        ("20,10,1", "expected --margins TOP,RIGHT,BOTTOM,LEFT in mm"),
        ("foo,0,0,0", "invalid top print margin (mm)"),
        ("0,-1,0,0", "finite and nonnegative"),
        ("0,0,NaN,0", "finite and nonnegative"),
        ("0,0,0,inf", "finite and nonnegative"),
        ("0,105,0,105", "leave no drawing area"),
        ("140,0,145,0", "leave no drawing area"),
    ] {
        let run = cli(&[
            "print",
            "tests/reference/wire.qca",
            "--margins",
            margins,
            "--output",
            output.to_str().unwrap(),
        ]);
        assert!(!run.status.success(), "{margins}");
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(stderr.contains(error), "{margins}: {stderr}");
        assert!(!output.exists());
    }
}

#[test]
fn print_selected_document_layers_control_content_and_bounds() {
    use qcadesigner_rs::legacy::{AnnotationKind, Bounds, Design, Function, NewCell};

    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let fixture = path("layers.qca");
    let mut design = Design::load("tests/reference/wire.qca").unwrap();
    design
        .add_annotation(
            Bounds {
                x: 110.,
                y: 0.,
                width: 30.,
                height: 10.,
            },
            AnnotationKind::Label {
                text: "NOTE".into(),
                rgb: [0, 0, 0],
            },
        )
        .unwrap();
    let distant = design.add_layer("Distant").unwrap();
    let mut cell = NewCell::at(distant, 600., 0.);
    cell.properties.function = Some(Function::Output);
    cell.properties.label = Some("FAR".into());
    design.add_cell(cell).unwrap();
    let text = design.text().replace(
        "status=0\npszDescription=Drawing",
        "status=2\npszDescription=Drawing",
    );
    fs::write(&fixture, text).unwrap();

    let run = cli(&["inspect", &fixture, "--layers", "true"]);
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8(run.stdout).unwrap(),
        "print_layer\tvisible\tname\n1\ttrue\tMain Cell Layer\n2\tfalse\tDrawing\n3\ttrue\tDistant\n"
    );
    for (name, layers, pages, labels, view) in [
        ("default", None, 4, [true, false], "-15 -24 186 261"),
        ("main", Some("1"), 1, [false, false], "-15 -24 186 261"),
        ("drawing", Some("2"), 1, [false, true], "104 -6 186 261"),
        (
            "distant-and-drawing",
            Some("3,2"),
            3,
            [true, true],
            "104 -24 186 261",
        ),
    ] {
        let output = path(&format!("{name}.html"));
        let mut args = vec![
            "print", &fixture, "--scale", "1", "--center", "false", "--output", &output,
        ];
        if let Some(layers) = layers {
            args.extend(["--layers", layers]);
        }
        let run = cli(&args);
        assert!(
            run.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let html = fs::read_to_string(output).unwrap();
        assert_eq!(
            html.matches("<section class=\"print-tile\"").count(),
            pages,
            "{name}"
        );
        assert!(html.contains(&format!("viewBox=\"{view}\"")), "{name}");
        assert_eq!(html.contains(">FAR</text>"), labels[0], "{name}");
        assert_eq!(html.contains(">NOTE</text>"), labels[1], "{name}");
    }
    let invalid = path("invalid.html");
    for (layers, error) in [
        ("4", "unknown print layer 4"),
        ("0", "expected a positive integer"),
        ("1,", "expected a positive integer"),
    ] {
        let run = cli(&["print", &fixture, "--output", &invalid, "--layers", layers]);
        assert!(!run.status.success());
        assert!(String::from_utf8_lossy(&run.stderr).contains(error));
        assert!(!std::path::Path::new(&invalid).exists());
    }
}

#[test]
fn print_native_substrate_and_ruler_match_postscript_outlines() {
    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let original = "tests/reference/ruler-c.qca";
    let ruler = path("ruler.qca");
    let both = path("both.qca");
    for args in [
        vec![
            "edit",
            original,
            "--op",
            "set-annotation",
            "--annotation",
            "1",
            "--x",
            "120",
            "--y",
            "30",
            "--width",
            "100",
            "--height",
            "20",
            "--output",
            &ruler,
        ],
        vec![
            "edit",
            &ruler,
            "--op",
            "add-annotation",
            "--x",
            "-30",
            "--y",
            "-30",
            "--width",
            "140",
            "--height",
            "100",
            "--grid-spacing",
            "20",
            "--output",
            &both,
        ],
    ] {
        let run = cli(&args);
        assert!(
            run.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }

    let render = |name: &str, design: &str, extra: &[&str]| {
        let output = path(&format!("{name}.html"));
        let mut args = vec!["print", design, "--output", &output];
        args.extend(extra);
        let run = cli(&args);
        assert!(
            run.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        fs::read_to_string(output).unwrap()
    };
    let fitted = render("fit", &both, &[]);
    assert!(fitted.contains("viewBox=\"-36 -36 262 112\""));
    assert!(fitted.contains("data-print-object=\"substrate\" x=\"-30\" y=\"-30\" width=\"140\" height=\"100\" fill=\"none\" stroke=\"#000\""));
    assert!(fitted.contains("data-print-object=\"ruler\" fill=\"#00ffff\" fill-rule=\"evenodd\""));
    assert!(
        fitted.contains("M 120 30 H 220 V 50 H 120 Z M 120.05 30.05 H 219.95 V 49.95 H 120.05 Z")
    );
    assert!(!fitted.contains("grid_spacing") && !fitted.contains("100 nm"));

    let tiled = render("tiled", &both, &["--scale", "1", "--center", "false"]);
    assert_eq!(tiled.matches("<section class=\"print-tile\"").count(), 2);
    assert!(tiled.contains("viewBox=\"150 -36 186 261\""));

    let ruler_only = render(
        "ruler-only",
        &both,
        &["--layers", "2", "--monochrome", "true"],
    );
    assert!(ruler_only.contains("viewBox=\"114 24 112 32\""));
    assert!(ruler_only.contains("data-print-object=\"ruler\" fill=\"#191919\""));
    assert!(!ruler_only.contains("data-print-object=\"substrate\""));
    assert!(!ruler_only.contains("<circle"));

    let substrate_only = render("substrate-only", &both, &["--layers", "3"]);
    assert!(substrate_only.contains("viewBox=\"-36 -36 152 112\""));
    assert!(substrate_only.contains("data-print-object=\"substrate\""));
    assert!(!substrate_only.contains("data-print-object=\"ruler\""));

    let small = render("small", &both, &["--scale", "0.25", "--center", "false"]);
    assert!(small.contains("viewBox=\"-36 -36 744 1044\""));
    assert!(!small.contains("data-print-object"));

    let zero_height = render("degenerate", original, &["--layers", "2"]);
    assert!(zero_height.contains("viewBox=\"-16 19 92 12\""));
    assert!(zero_height.contains("<line data-print-object=\"ruler\" x1=\"-10\" y1=\"25\" x2=\"70\" y2=\"25\" stroke=\"#00ffff\""));
}

#[test]
fn print_custom_paper_rotates_dimensions_and_keeps_margins_on_their_edges() {
    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let wire = path("wide.qca");
    let output = cli(&[
        "move",
        "tests/reference/wire.qca",
        "--cell",
        "c0004",
        "--dx",
        "540",
        "--dy",
        "0",
        "--output",
        &wire,
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    for (landscape, size, sheets, second_view) in [
        ("false", "140.5mm 240.5mm", 7, "85.5 -24 100.5 198.5"),
        ("true", "240.5mm 140.5mm", 4, "185.5 -24 200.5 98.5"),
    ] {
        let page = path(&format!("{landscape}.html"));
        let output = cli(&[
            "print",
            &wire,
            "--paper-size",
            "140.5x240.5",
            "--landscape",
            landscape,
            "--margins",
            "20,15,10,25",
            "--scale",
            "1",
            "--center",
            "false",
            "--output",
            &page,
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let html = fs::read_to_string(page).unwrap();
        assert!(html.contains(&format!("size:{size};margin:20mm 15mm 10mm 25mm")));
        assert_eq!(
            html.matches("<section class=\"print-tile\"").count(),
            sheets
        );
        assert!(html.contains(&format!("viewBox=\"{second_view}\"")));
    }
}

#[test]
fn print_custom_paper_rejects_invalid_dimensions_and_presets_before_creating_output() {
    let scratch = Scratch::new();
    let path = scratch.0.join("invalid.html");
    for (size, letter, message) in [
        (
            "100,200",
            "false",
            "expected --paper-size WIDTHxHEIGHT in mm",
        ),
        ("0x200", "false", "positive, finite dimensions"),
        ("100x-200", "false", "positive, finite dimensions"),
        ("NaNx200", "false", "positive, finite dimensions"),
        ("100xinf", "false", "positive, finite dimensions"),
        ("24x200", "false", "print margins leave no drawing area"),
        ("100x36", "false", "print margins leave no drawing area"),
        (
            "100x200",
            "true",
            "choose either custom paper size or US Letter",
        ),
    ] {
        let output = cli(&[
            "print",
            "tests/reference/wire.qca",
            "--paper-size",
            size,
            "--letter",
            letter,
            "--output",
            path.to_str().unwrap(),
        ]);
        assert!(!output.status.success(), "{size} {letter}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(message), "{size} {letter}: {stderr}");
        assert!(!path.exists());
    }
}

#[test]
fn print_native_postscript_shares_layout_and_encodes_label_text() {
    use qcadesigner_rs::legacy::{AnnotationKind, Bounds, Design};

    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let circuit = path("wide.qca");
    let mut design = Design::load("tests/reference/wire.qca").unwrap();
    design.move_cell(4, 540., 0.).unwrap();
    design
        .add_annotation(
            Bounds {
                x: 5.,
                y: 30.,
                width: 70.,
                height: 10.,
            },
            AnnotationKind::Label {
                text: "(A) \\ é α".into(),
                rgb: [0, 0, 0],
            },
        )
        .unwrap();
    fs::write(&circuit, design.text()).unwrap();

    let export = |name: &str, format: &str, extra: &[&str]| {
        let output = path(name);
        let mut args = vec![
            "print",
            &circuit,
            "--format",
            format,
            "--paper-size",
            "140.5x240.5",
            "--landscape",
            "true",
            "--margins",
            "20,15,10,25",
            "--scale",
            "1",
            "--center",
            "false",
            "--output",
            &output,
        ];
        args.extend(extra);
        let run = cli(&args);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        fs::read_to_string(output).unwrap()
    };
    let html = export("wide.html", "html", &[]);
    let ps = export("wide.ps", "postscript", &[]);
    let repeated = export("wide-repeat.ps", "ps", &[]);
    assert_eq!(ps, repeated);
    assert!(ps.starts_with("%!PS-Adobe-3.0\n"));
    assert!(ps.contains("%%Pages: 4\n"));
    assert!(ps.contains("%%BoundingBox: 0 0 682 399\n"));
    assert!(ps.contains("/PageSize [681.732"));
    assert_eq!(
        ps.matches("\n%%Page: ").count(),
        html.matches("<section class=\"print-tile\"").count()
    );
    assert!(ps.contains("<284129205c20e9203f>"));
    assert!(ps.contains("rectclip\n"));
    assert!(ps.contains("%%Page: 4 4\n"));
    assert!(ps.ends_with("%%Trailer\n%%EOF\n"));

    let drawing_only = export("drawing.ps", "ps", &["--layers", "2"]);
    assert!(drawing_only.contains("%%Pages: 1\n"));
    assert!(drawing_only.contains("<284129205c20e9203f>"));
    assert!(!drawing_only.contains(" arc stroke"));

    let invalid = path("invalid.ps");
    let run = cli(&["print", &circuit, "--format", "pdf", "--output", &invalid]);
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("expected --format html or postscript"));
    assert!(!std::path::Path::new(&invalid).exists());
}

#[test]
fn print_legacy_presets_keep_c_dimensions_and_orientation() {
    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let wire = "tests/reference/wire.qca";
    for (name, paper, landscape, expected_points) in [
        ("ledger", "ledger", "false", [1224.57, 790.86]),
        ("ledger-rotated", "Ledger", "true", [790.86, 1224.57]),
        ("a5", "A5", "false", [419.53, 595.28]),
    ] {
        let output = path(&format!("{name}.ps"));
        let run = cli(&[
            "print",
            wire,
            "--paper",
            paper,
            "--landscape",
            landscape,
            "--format",
            "postscript",
            "--scale",
            "1",
            "--output",
            &output,
        ]);
        assert!(
            run.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let ps = fs::read_to_string(output).unwrap();
        let size = ps
            .split_once("/PageSize [")
            .unwrap()
            .1
            .split_once(']')
            .unwrap()
            .0;
        let points: Vec<f64> = size
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        assert_eq!(points.len(), 2);
        assert!(points
            .iter()
            .zip(expected_points)
            .all(|(actual, expected)| (actual - expected).abs() < 1e-9));
        assert!(ps.contains("%%Pages: 1\n"));
    }
    for (name, args) in [
        ("old-letter.html", ["--letter", "true"]),
        ("named-letter.html", ["--paper", "Letter"]),
    ] {
        let run = cli(&["print", wire, args[0], args[1], "--output", &path(name)]);
        assert!(run.status.success());
    }
    assert_eq!(
        fs::read(path("old-letter.html")).unwrap(),
        fs::read(path("named-letter.html")).unwrap()
    );

    let invalid = path("invalid.html");
    let run = cli(&["print", wire, "--paper", "unknown", "--output", &invalid]);
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("unknown paper preset"));
    let run = cli(&[
        "print",
        wire,
        "--paper",
        "A5",
        "--paper-size",
        "100x200",
        "--output",
        &invalid,
    ]);
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("choose one of --paper"));
    assert!(!std::path::Path::new(&invalid).exists());
}

#[test]
fn print_convertible_units_produce_the_same_layout() {
    let scratch = Scratch::new();
    let path = |name: &str| scratch.0.join(name).to_str().unwrap().to_owned();
    let wire = "tests/reference/wire.qca";
    let mut baseline = None;
    for (unit, paper, margins) in [
        ("mm", "101.6x203.2", "12.7,12.7,12.7,12.7"),
        ("cm", "10.16x20.32", "1.27,1.27,1.27,1.27"),
        ("in", "4x8", "0.5,0.5,0.5,0.5"),
        ("pt", "288x576", "36,36,36,36"),
    ] {
        let output = path(&format!("{unit}.html"));
        let run = cli(&[
            "print",
            wire,
            "--paper-size",
            paper,
            "--units",
            unit,
            "--margins",
            margins,
            "--scale",
            "1",
            "--output",
            &output,
        ]);
        assert!(
            run.status.success(),
            "{unit}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let html = fs::read_to_string(output).unwrap();
        assert_eq!(html.matches("<section class=\"print-tile\"").count(), 2);
        assert_eq!(
            &html,
            baseline.get_or_insert_with(|| html.clone()),
            "{unit}"
        );
    }
}
