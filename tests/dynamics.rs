use qcadesigner_rs::{
    coherence::{self, Dynamics, Method},
    legacy::{Design, Function},
    regression::{compare, Category, Tolerance, Waveform},
    sim::{Config, Inputs},
};
use std::{fs, path::Path};

#[test]
fn pinned_waveforms_and_cycle_energy() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let c = Config {
        radius: 80.,
        randomize: false,
        ..Config::default()
    };
    for name in ["wire", "inverter", "majority", "demux"] {
        let design = Design::load(root.join(format!("{name}.qca"))).unwrap();
        let columns = |role| -> Vec<String> {
            design
                .io(role)
                .iter()
                .map(|&i| design.cells[i].identifier())
                .collect()
        };
        for energy in [false, true] {
            for method in [Method::Euler, Method::ComponentRk4] {
                if name != "wire" && method != Method::Euler {
                    continue;
                }
                let d = Dynamics {
                    duration: 2.4e-13,
                    method,
                    period: 4e-14,
                    input_period: 4e-14,
                    slope: 1e-14,
                    ..Dynamics::new(energy)
                };
                let s = coherence::simulate(&design, &c, &d, &Inputs::Exhaustive, None, |_| {})
                    .unwrap();
                let stem = format!(
                    "dynamic/{name}-{}-{}",
                    if energy { "energy" } else { "coherence" },
                    if method == Method::Euler {
                        "euler"
                    } else {
                        "rk4"
                    }
                );
                let reference =
                    Waveform::parse(&fs::read_to_string(root.join(format!("{stem}.csv"))).unwrap())
                        .unwrap();
                let mut buffer = Vec::new();
                s.write_csv(&mut buffer).unwrap();
                let actual = Waveform::parse(std::str::from_utf8(&buffer).unwrap()).unwrap();
                for (category, cols, absolute) in [
                    (Category::Inputs, columns(Function::Input), 4e-13),
                    (Category::Outputs, columns(Function::Output), 1e-12),
                    (
                        Category::Clocks,
                        (0..4).map(|k| format!("clock{k}")).collect(),
                        1e-32,
                    ),
                ] {
                    compare(
                        &reference,
                        &actual,
                        category,
                        &cols,
                        None,
                        Tolerance {
                            absolute,
                            relative: 0.,
                        },
                    )
                    .unwrap()
                    .ensure_matches()
                    .unwrap_or_else(|e| panic!("{stem}: {e}"));
                }
                if energy {
                    let info = s.dynamics.unwrap();
                    let totals = info.cycles.unwrap();
                    let reference = fs::read_to_string(root.join(format!(
                        "{stem}{}.energy.csv",
                        if name == "demux" { "-all-cells" } else { "" }
                    )))
                    .unwrap();
                    assert_eq!(totals.len(), reference.lines().skip(1).count());
                    if name == "demux" {
                        let legacy =
                            fs::read_to_string(root.join(format!("{stem}.energy.csv"))).unwrap();
                        let legacy_bath: f64 = legacy
                            .lines()
                            .nth(1)
                            .unwrap()
                            .split(',')
                            .nth(1)
                            .unwrap()
                            .parse()
                            .unwrap();
                        assert!(totals[0].bath / 1.602176462e-19 - legacy_bath > 0.003);
                    }
                    for (index, (cycle, line)) in
                        totals.iter().zip(reference.lines().skip(1)).enumerate()
                    {
                        let cols: Vec<f64> = line.split(',').map(|v| v.parse().unwrap()).collect();
                        assert_eq!(cols[0], (index + 2) as f64);
                        for (j, actual) in [cycle.bath, cycle.clock, cycle.balance()]
                            .into_iter()
                            .enumerate()
                        {
                            let expected = cols[j + 1];
                            // C prints five significant digits; allow half the last printed place.
                            assert!(
                                (actual / 1.602176462e-19 - expected).abs()
                                    <= 0.501 * 10f64.powf(expected.abs().log10().floor() - 4.),
                                "{stem} cycle {index} channel {j}: {} vs {expected}",
                                actual / 1.602176462e-19
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn independent_combinational_truth_at_hold() {
    use qcadesigner_rs::experiment::{TruthTable, Verification};
    use qcadesigner_rs::sim;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    for (name, table) in [
        ("wire", "c0001,c0004\n0,0\n1,1"),
        ("inverter", "c0001,c0002\n0,1\n1,0"),
        ("majority", "c0001,c0002,c0003,c0005\n0,0,0,0\n0,0,1,0\n0,1,0,0\n0,1,1,1\n1,0,0,0\n1,0,1,1\n1,1,0,1\n1,1,1,1"),
    ] {
        let design=Design::load(root.join(format!("{name}.qca"))).unwrap();
        let truth=TruthTable::parse(&design,table).unwrap_or_else(|e|panic!("{name}: {e}"));
        let verify=Verification{cycles_per_row:4,phase:0.375,threshold:0.5};
        let inputs=Inputs::Vectors{rows:truth.inputs.clone(),cycles_per_row:verify.cycles_per_row};
        let c=Config{radius:80.,randomize:false,..Config::default()};
        let bistable=sim::simulate(&design,&c,&inputs,None,|_|{}).unwrap();
        assert!(verify.verify(&bistable,&truth).unwrap(),"{name} bistable");
        let coherent=coherence::simulate(&design,&c,&Dynamics::new(false),&inputs,None,|_|{}).unwrap();
        assert!(verify.verify(&coherent,&truth).unwrap(),"{name} coherence");

        let energy=Dynamics {duration:4e-12*4.*truth.inputs.len() as f64,..Dynamics::new(true)};
        let driven=coherence::simulate(&design,&c,&energy,&inputs,None,|_|{}).unwrap();
        let energy_hold=Verification{phase:0.75,threshold:0.4,..verify};
        assert!(energy_hold.verify(&driven,&truth).unwrap(),"{name} energy");
    }
}

#[test]
fn pinned_c_native_vector_waveform() {
    use qcadesigner_rs::legacy::VectorTable;
    let design = Design::parse(include_str!("reference/majority.qca")).unwrap();
    let vectors = VectorTable::parse(include_str!("reference/dynamic/majority.vt"), 3).unwrap();
    let (design, inputs) = vectors.prepare(&design, 1).unwrap();
    let config = Config {
        radius: 80.,
        randomize: false,
        ..Config::default()
    };
    let opt = Dynamics {
        duration: 2.4e-13,
        ..Dynamics::new(false)
    };
    let sim = coherence::simulate(&design, &config, &opt, &inputs, None, |_| {}).unwrap();
    let mut buffer = Vec::new();
    sim.write_csv(&mut buffer).unwrap();
    let actual = Waveform::parse(std::str::from_utf8(&buffer).unwrap()).unwrap();
    let expected = Waveform::parse(include_str!(
        "reference/dynamic/majority-vector-coherence.csv"
    ))
    .unwrap();
    for (category, columns, absolute) in [
        (
            Category::Inputs,
            ["c0001", "c0002", "c0003"].map(str::to_owned).to_vec(),
            4e-13,
        ),
        (Category::Outputs, vec!["c0005".into()], 1e-12),
        (
            Category::Clocks,
            (0..4).map(|i| format!("clock{i}")).collect(),
            1e-32,
        ),
    ] {
        compare(
            &expected,
            &actual,
            category,
            &columns,
            None,
            Tolerance {
                absolute,
                relative: 0.,
            },
        )
        .unwrap()
        .ensure_matches()
        .unwrap();
    }
}
