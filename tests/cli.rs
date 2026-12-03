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
    assert!(contents.contains("[BUS_DATA]\n1 0\n"));
    assert_eq!(fs::read_to_string(csv).unwrap().lines().count(), 2401);
}
