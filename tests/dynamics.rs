use qcadesigner_rs::{
    coherence::{self,Dynamics,Method}, legacy::Design,
    regression::{Category,Tolerance,Waveform,compare}, sim::{Config,Inputs},
};
use std::{fs,path::Path};

#[test]
fn pinned_wire_waveforms_and_cycle_energy() {
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let design=Design::load(root.join("wire.qca")).unwrap();
    let c=Config{radius:80.,randomize:false,..Config::default()};
    for energy in [false,true] {
        for method in [Method::Euler,Method::ComponentRk4] {
            let d=Dynamics{duration:2.4e-13,method,period:4e-14,input_period:4e-14,slope:1e-14,..Dynamics::new(energy)};
            let s=coherence::simulate(&design,&c,&d,&Inputs::Exhaustive,None,|_|{}).unwrap();
            let stem=format!("dynamic/wire-{}-{}",if energy{"energy"}else{"coherence"},if method==Method::Euler{"euler"}else{"rk4"});
            let reference=Waveform::parse(&fs::read_to_string(root.join(format!("{stem}.csv"))).unwrap()).unwrap();
            let mut buffer=Vec::new();s.write_csv(&mut buffer).unwrap();
            let actual=Waveform::parse(std::str::from_utf8(&buffer).unwrap()).unwrap();
            for (category,cols,absolute) in [(Category::Inputs,vec!["c0001".into()],4e-13),(Category::Outputs,vec!["c0004".into()],1e-12),(Category::Clocks,(0..4).map(|k|format!("clock{k}")).collect(),1e-32)]{
                compare(&reference,&actual,category,&cols,None,Tolerance{absolute,relative:0.}).unwrap().ensure_matches().unwrap();
            }
            if energy {
                let info=s.dynamics.unwrap();
                let totals=info.cycles.unwrap();
                let reference=fs::read_to_string(root.join(format!("{stem}.energy.csv"))).unwrap();
                assert_eq!(totals.len(),reference.lines().skip(1).count());
                for (index,(cycle,line)) in totals.iter().zip(reference.lines().skip(1)).enumerate(){
                    let cols:Vec<f64>=line.split(',').map(|v|v.parse().unwrap()).collect();
                    assert_eq!(cols[0],(index+2) as f64);
                    for (j,actual) in [cycle.bath,cycle.clock,cycle.balance()].into_iter().enumerate(){
                        let expected=cols[j+1];
                        // C prints five significant digits; allow half the last printed place.
                        assert!((actual/1.602176462e-19-expected).abs()<=0.501*10f64.powf(expected.abs().log10().floor()-4.));
                    }
                }
            }
        }
    }
}
