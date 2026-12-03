use qcadesigner_rs::{
    legacy::{Design, Function},
    regression::{compare, Category, Tolerance, Waveform},
    sim::{simulate, Config, Inputs},
};
use std::{fs, path::Path};

fn fixture(name: &str) -> String {
    fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/reference")
            .join(name),
    )
    .unwrap()
}
fn waveform(s: &qcadesigner_rs::sim::Simulation) -> Waveform {
    let mut bytes = Vec::new();
    s.write_csv(&mut bytes).unwrap();
    Waveform::parse(std::str::from_utf8(&bytes).unwrap()).unwrap()
}
#[test]
fn upstream_c_parity_and_seed_independence() {
    for circuit in ["wire", "inverter", "majority", "demux"] {
        let d = Design::parse(&fixture(&format!("{circuit}.qca"))).unwrap();
        for legacy in [true, false] {
            let mode = if legacy { "legacy" } else { "corrected" };
            let reference = Waveform::parse(&fixture(&format!("{circuit}-c-{mode}.csv"))).unwrap();
            let c = Config {
                samples: 1280,
                randomize: false,
                legacy_convergence: legacy,
                ..Config::default()
            };
            let simulation = simulate(&d, &c, &Inputs::Exhaustive, None, |_| {}).unwrap();
            assert_eq!(simulation.unconverged, 0, "{circuit}/{mode}");
            let actual = waveform(&simulation);
            let input: Vec<_> = d
                .io(Function::Input)
                .iter()
                .map(|&i| d.cells[i].identifier())
                .collect();
            let output: Vec<_> = d
                .io(Function::Output)
                .iter()
                .map(|&i| d.cells[i].identifier())
                .collect();
            let clocks: Vec<_> = (0..4).map(|k| format!("clock{k}")).collect();
            for (category, columns, tolerance) in [
                (Category::Inputs, &input, Tolerance::EXACT),
                (
                    Category::Clocks,
                    &clocks,
                    Tolerance {
                        absolute: 1e-32,
                        relative: 1e-12,
                    },
                ),
                (
                    Category::Outputs,
                    &output,
                    Tolerance {
                        absolute: 1e-10,
                        relative: 1e-10,
                    },
                ),
            ] {
                let report =
                    compare(&reference, &actual, category, columns, None, tolerance).unwrap();
                println!("{circuit}/{mode}: {report:?}");
                report.ensure_matches().unwrap();
            }
            // End of each output's low-clock hold plateau, after startup. This is numerical
            // settled C/Rust parity, not a claim about logical latency or functional truth.
            for &i in &d.io(Function::Output) {
                let clock = &reference.columns[&format!("clock{}", d.cells[i].clock)];
                let rows: Vec<_> = (1..reference.samples - 1)
                    .filter(|&j| {
                        clock[j] <= c.clock_low * (1. + 1e-12)
                            && clock[j + 1] > c.clock_low * (1. + 1e-12)
                    })
                    .collect();
                if circuit != "demux" {
                    for &sample in &rows {
                        let high_inputs = input
                            .iter()
                            .filter(|id| actual.columns[*id][sample] > 0.)
                            .count();
                        let high = if circuit == "inverter" {
                            high_inputs == 0
                        } else {
                            high_inputs * 2 > input.len()
                        };
                        let value = actual.columns[&d.cells[i].identifier()][sample];
                        assert!(
                            if high { value >= 0.5 } else { value <= -0.5 },
                            "{circuit}/{mode}: hold logic failure at {sample}, value {value}"
                        );
                    }
                }
                compare(
                    &reference,
                    &actual,
                    Category::Settled,
                    &[d.cells[i].identifier()],
                    Some(&rows),
                    Tolerance {
                        absolute: 1e-10,
                        relative: 1e-10,
                    },
                )
                .unwrap()
                .ensure_matches()
                .unwrap();
            }
            let other = simulate(
                &d,
                &Config {
                    seed: 987654321,
                    ..c
                },
                &Inputs::Exhaustive,
                None,
                |_| {},
            )
            .unwrap();
            let other = waveform(&other);
            let all: Vec<_> = actual.columns.keys().cloned().collect();
            compare(
                &actual,
                &other,
                Category::Outputs,
                &all,
                None,
                Tolerance::EXACT,
            )
            .unwrap()
            .ensure_matches()
            .unwrap();
        }
    }
}

/// Historical exports are seeded Rust baselines, deliberately NOT C reference results.
#[test]
fn historical_demux_exhaustive_and_explicit_vectors() {
    use qcadesigner_rs::experiment::{TruthTable, Verification};
    let d = Design::parse(include_str!("../circuit.qca")).unwrap();
    assert_eq!(d.text(), fixture("demux.qca"));
    let truth = TruthTable::parse(&d, include_str!("../demux-truth.csv")).unwrap();
    for (saved, legacy, inputs) in [
        (
            include_str!("../rust-results.csv"),
            false,
            Inputs::Exhaustive,
        ),
        (
            include_str!("../rust-legacy-results.csv"),
            true,
            Inputs::Exhaustive,
        ),
        (
            include_str!("../demux-vectors.csv"),
            false,
            Inputs::Vectors {
                rows: truth.inputs.clone(),
                cycles_per_row: 4,
            },
        ),
    ] {
        let c = Config {
            legacy_convergence: legacy,
            ..Config::default()
        };
        let simulation = simulate(&d, &c, &inputs, None, |_| {}).unwrap();
        // Preserve the known iteration-limit diagnostic; legacy overwrite masks it.
        let expected_unconverged = usize::from(!legacy && matches!(inputs, Inputs::Exhaustive));
        assert_eq!(simulation.unconverged, expected_unconverged);
        if expected_unconverged != 0 {
            let extended = simulate(
                &d,
                &Config {
                    max_iterations: 1000,
                    ..c.clone()
                },
                &inputs,
                None,
                |_| {},
            )
            .unwrap();
            assert_eq!(
                extended.unconverged, 0,
                "iteration-cap diagnostic must resolve with a larger cap"
            );
        }
        let actual = waveform(&simulation);
        let reference = Waveform::parse(saved).unwrap();
        let all: Vec<_> = reference.columns.keys().cloned().collect();
        compare(
            &reference,
            &actual,
            Category::Outputs,
            &all,
            None,
            Tolerance {
                absolute: 1e-32,
                relative: 1e-10,
            },
        )
        .unwrap()
        .ensure_matches()
        .unwrap();
        if let Inputs::Vectors { rows, .. } = inputs {
            for (bit, &i) in d.io(Function::Input).iter().enumerate() {
                for sample in 0..c.samples {
                    assert_eq!(
                        actual.columns[&d.cells[i].identifier()][sample],
                        if rows[sample * rows.len() / c.samples][bit] {
                            1.
                        } else {
                            -1.
                        }
                    );
                }
            }
            // The unchanged historical waveform does NOT satisfy the supplied truth
            // table. Half-cycle outputs are released; even at hold (phase .375),
            // row (1,0) has a negative c0004 instead of the expected positive value.
            // Do not silently bless a functionally incorrect baseline or change physics.
            for phase in [0.5, 0.375] {
                assert!(!Verification {
                    cycles_per_row: 4,
                    phase,
                    threshold: 0.5
                }
                .verify(&simulation, &truth)
                .unwrap());
            }
        }
    }
}

#[test]
fn strict_csv_rejects_malformed_data() {
    for text in [
        "",
        "sample,c0001\n",
        "sample,c0001,c0001\n0,1,1\n",
        "sample,c0001\n1,1\n",
        "sample,c0001\n0,NaN\n",
        "sample,c0001\n0,inf\n",
        "sample,c0001\n0,1,2\n",
        "sample,c0001\n0,\n",
        "sample,c0001\n0,1\n\n",
        "sample,\n0,1\n",
        "sample,c0001\n0,1\n0,2\n",
    ] {
        assert!(Waveform::parse(text).is_err(), "accepted {text:?}");
    }
}
#[test]
fn comparator_negative_tests_and_diagnostics() {
    let r = Waveform::parse("sample,c0001,clock0\n0,1,1e-22\n1,-1,2e-22\n").unwrap();
    let a = Waveform::parse("sample,clock0,c0001\n0,1e-22,1\n1,2e-22,-0.9\n").unwrap();
    let wrong_clock = Waveform::parse("sample,c0001,clock0\n0,1,1.01e-22\n1,-1,2e-22\n").unwrap();
    assert!(compare(
        &r,
        &wrong_clock,
        Category::Clocks,
        &["clock0".into()],
        None,
        Tolerance {
            absolute: 1e-32,
            relative: 1e-12
        }
    )
    .unwrap()
    .ensure_matches()
    .is_err());
    for category in [
        Category::Inputs,
        Category::Clocks,
        Category::Settled,
        Category::Outputs,
    ] {
        let report = compare(
            &r,
            &a,
            category,
            &["c0001".into()],
            Some(&[1]),
            Tolerance::EXACT,
        )
        .unwrap();
        let error = report.ensure_matches().unwrap_err();
        assert!(
            error.contains("sample 1")
                && error.contains("c0001")
                && error.contains("expected")
                && error.contains("allowed")
        );
    }
    let cols = vec!["c0001".into()];
    assert!(compare(
        &r,
        &a,
        Category::Outputs,
        &cols,
        None,
        Tolerance {
            absolute: 0.11,
            relative: 0.
        }
    )
    .unwrap()
    .ensure_matches()
    .is_ok());
    assert!(compare(
        &r,
        &a,
        Category::Outputs,
        &cols,
        None,
        Tolerance {
            absolute: 0.,
            relative: 0.11
        }
    )
    .unwrap()
    .ensure_matches()
    .is_ok());
    for t in [
        Tolerance {
            absolute: -1.,
            relative: 0.,
        },
        Tolerance {
            absolute: 0.,
            relative: f64::NAN,
        },
    ] {
        assert!(compare(&r, &a, Category::Outputs, &cols, None, t).is_err());
    }
    for rows in [vec![], vec![2], vec![0, 0]] {
        assert!(compare(
            &r,
            &a,
            Category::Settled,
            &cols,
            Some(&rows),
            Tolerance::EXACT
        )
        .is_err());
    }
    assert!(compare(&r, &a, Category::Settled, &cols, None, Tolerance::EXACT).is_err());
    assert!(compare(&r, &a, Category::Outputs, &[], None, Tolerance::EXACT).is_err());
    assert!(compare(
        &r,
        &a,
        Category::Outputs,
        &["missing".into()],
        None,
        Tolerance::EXACT
    )
    .is_err());
    let short = Waveform::parse("sample,c0001\n0,1\n").unwrap();
    assert!(compare(&r, &short, Category::Outputs, &cols, None, Tolerance::EXACT).is_err());
}
