use qcadesigner_rs::{
    experiment::{Sweep, TruthTable, Verification},
    legacy::{Design, Function},
    sim::{self, Config, Inputs},
};
const WIRE: &str = include_str!("../examples/wire.qca");
const TRUTH: &str = include_str!("../examples/wire-truth.csv");
#[test]
fn lossless_roundtrip() {
    let d = Design::parse(WIRE).unwrap();
    assert_eq!(d.text(), WIRE);
    assert_eq!(d.cells.len(), 2);
    assert_eq!(d.cells[0].function, Function::Input);
    assert_eq!(d.cells[1].label, "Y");
    let crlf = WIRE.replace('\n', "\r\n");
    assert_eq!(Design::parse(&crlf).unwrap().text(), crlf);
}
#[test]
fn move_preserves_other_cells_and_dot_offsets() {
    let mut d = Design::parse(WIRE).unwrap();
    let before = d.cells[1].clone();
    d.move_cell(2, 1.25, -0.5).unwrap();
    let saved = Design::parse(&d.text()).unwrap();
    assert_eq!(saved.cells[0].x, 0.);
    assert_eq!(saved.cells[1].x, 21.25);
    assert_eq!(saved.cells[1].y, -0.5);
    assert_eq!(saved.cells[1].dots[0].x, before.dots[0].x + 1.25);
    assert_eq!(saved.cells[1].dots[0].y, before.dots[0].y - 0.5);
    assert!(d.text().contains("y=-15.500000000000000"));
}
#[test]
fn invalid_dot_count_rejected() {
    assert!(Design::parse(&WIRE.replace("number_of_dots=4", "number_of_dots=3")).is_err());
}
#[test]
fn truth_table_reorders_columns() {
    let d = Design::parse(WIRE).unwrap();
    let t = TruthTable::parse(&d, "c0002,c0001\n1,0\n").unwrap();
    assert_eq!(t.inputs, vec![vec![false]]);
    assert_eq!(t.outputs, vec![vec![true]]);
    assert!(TruthTable::parse(&d, "c0001,c0001\n1,0\n").is_err());
}
#[test]
fn bistable_wire_follows_input_at_hold() {
    let d = Design::parse(WIRE).unwrap();
    let t = TruthTable::parse(&d, TRUTH).unwrap();
    let c = Config {
        samples: 256,
        randomize: false,
        ..Default::default()
    };
    let s = sim::simulate(
        &d,
        &c,
        &Inputs::Vectors {
            rows: t.inputs.clone(),
            cycles_per_row: 2,
        },
        None,
        |_| {},
    )
    .unwrap();
    assert_eq!(s.unconverged, 0);
    assert_eq!(s.samples, 256);
    assert!(Verification {
        cycles_per_row: 2,
        phase: 0.5,
        threshold: 0.5
    }
    .verify(&s, &t)
    .unwrap());
}
#[test]
fn seeded_solver_is_reproducible() {
    let d = Design::parse(WIRE).unwrap();
    let c = Config {
        samples: 256,
        ..Default::default()
    };
    let a = sim::simulate(&d, &c, &Inputs::Exhaustive, None, |_| {}).unwrap();
    let b = sim::simulate(&d, &c, &Inputs::Exhaustive, None, |_| {}).unwrap();
    assert_eq!(a.traces[1].values, b.traces[1].values);
}
#[test]
fn bounded_grid() {
    let s = Sweep {
        cells: vec![1, 2],
        radius: 1.,
        step: 1.,
        max_cases: 10,
    };
    assert_eq!(s.offsets().unwrap().len(), 5);
    assert!(Sweep { max_cases: 9, ..s }.offsets().is_err());
}
#[test]
fn invalid_simulation_rejected() {
    let d = Design::parse(WIRE).unwrap();
    let c = Config {
        clock_low: 0.,
        ..Default::default()
    };
    assert!(sim::simulate(&d, &c, &Inputs::Exhaustive, None, |_| {}).is_err());
}
#[test]
fn coincidence_is_reported() {
    let mut d = Design::parse(WIRE).unwrap();
    d.move_cell(2, -20., 0.).unwrap();
    assert!(sim::simulate(&d, &Config::default(), &Inputs::Exhaustive, None, |_| {}).is_err());
}
