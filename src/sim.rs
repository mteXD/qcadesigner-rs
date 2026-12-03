//! Bistable equations ported from QCADesigner-E (Konrad Walus and contributors).
//! Experimental: compare against the original simulator before scientific use.
use crate::{
    legacy::{Cell, Design, Function},
    Result,
};
use std::f64::consts::PI;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct Config {
    pub samples: usize,
    pub tolerance: f64,
    pub radius: f64,
    pub epsilon_r: f64,
    pub clock_high: f64,
    pub clock_low: f64,
    pub clock_shift: f64,
    pub amplitude: f64,
    pub max_iterations: usize,
    pub layer_separation: f64,
    pub randomize: bool,
    pub seed: u64,
    /// Reproduce upstream's per-cell overwrite of the stability flag (not recommended).
    pub legacy_convergence: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            samples: 12800,
            tolerance: 1e-3,
            radius: 65.,
            epsilon_r: 12.9,
            clock_high: 9.8e-22,
            clock_low: 3.8e-23,
            clock_shift: 0.,
            amplitude: 2.,
            max_iterations: 100,
            layer_separation: 11.5,
            randomize: true,
            seed: 42,
            legacy_convergence: false,
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if self.samples == 0
            || self.samples > 10_000_000
            || self.max_iterations == 0
            || self.max_iterations > 100_000
        {
            return Err("invalid samples/iteration limit".into());
        }
        for (name, v) in [
            ("tolerance", self.tolerance),
            ("radius", self.radius),
            ("epsilon_r", self.epsilon_r),
            ("clock_high", self.clock_high),
            ("clock_low", self.clock_low),
            ("amplitude", self.amplitude),
            ("layer separation", self.layer_separation),
        ] {
            if !v.is_finite() || v <= 0. {
                return Err(format!("{name} must be positive and finite"));
            }
        }
        if self.clock_high < self.clock_low || !self.clock_shift.is_finite() {
            return Err("invalid clock bounds/shift".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone)]
pub enum Inputs {
    Exhaustive,
    Vectors {
        rows: Vec<Vec<bool>>,
        cycles_per_row: usize,
    },
}
#[derive(Debug, Clone)]
pub struct Trace {
    pub id: usize,
    pub label: String,
    pub values: Vec<f64>,
}
#[derive(Debug, Clone)]
pub struct Simulation {
    pub dynamics: Option<crate::coherence::RunInfo>,
    pub traces: Vec<Trace>,
    pub clocks: [Vec<f64>; 4],
    pub unconverged: usize,
    pub samples: usize,
}
impl Simulation {
    pub fn trace(&self, id: usize) -> Result<&Trace> {
        self.traces
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("no trace for c{id:04}"))
    }
    pub fn write_csv(&self, mut w: impl Write) -> Result<()> {
        write!(w, "sample").map_err(io)?;
        for t in &self.traces {
            write!(w, ",c{:04}", t.id).map_err(io)?;
        }
        for k in 0..4 {
            write!(w, ",clock{k}").map_err(io)?;
        }
        writeln!(w).map_err(io)?;
        for j in 0..self.samples {
            write!(w, "{j}").map_err(io)?;
            for t in &self.traces {
                write!(w, ",{:.12e}", t.values[j]).map_err(io)?;
            }
            for c in &self.clocks {
                write!(w, ",{:.12e}", c[j]).map_err(io)?;
            }
            writeln!(w).map_err(io)?;
        }
        w.flush().map_err(io)?;
        Ok(())
    }
}
fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn kink(a: &Cell, b: &Cell, z: f64, eps: f64) -> Result<f64> {
    let mut same = 0.;
    let mut diff = 0.;
    for (i, da) in a.dots.iter().enumerate() {
        for (j, db) in b.dots.iter().enumerate() {
            let d = ((da.x - db.x).powi(2) + (da.y - db.y).powi(2) + z * z).sqrt() * 1e-9;
            if !d.is_finite() || d == 0. {
                return Err(format!(
                    "coincident dots in {} and {}",
                    a.identifier(),
                    b.identifier()
                ));
            }
            let charge = if (i + j) % 2 == 0 {
                6.417423538e-39
            } else {
                -6.417423538e-39
            };
            same += charge / d;
            diff -= charge / d;
        }
    }
    let energy = (diff - same) / (1.112650056e-10 * eps);
    if !energy.is_finite() {
        return Err("non-finite kink energy".into());
    }
    Ok(energy)
}
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}
pub(crate) fn shuffle(order: &mut [Vec<usize>], rng: &mut Rng) {
    for layer in order {
        let n = layer.len();
        for _ in 0..n {
            let a = (rng.next() % n as u64) as usize;
            let b = (rng.next() % n as u64) as usize;
            layer.swap(a, b);
        }
    }
}

pub fn simulate(
    d: &Design,
    c: &Config,
    inputs: &Inputs,
    cancel: Option<&AtomicBool>,
    mut progress: impl FnMut(f32),
) -> Result<Simulation> {
    c.validate()?;
    if d.cells.is_empty() {
        return Err("empty circuit".into());
    }
    let ins = d.io(Function::Input);
    let outs = d.io(Function::Output);
    if outs.is_empty() {
        return Err("circuit has no outputs".into());
    }
    let driven_order = match inputs {
        Inputs::Exhaustive => d.exhaustive_order(Function::Input)?,
        Inputs::Vectors { .. } => ins.clone(),
    };
    let cycles = match inputs {
        Inputs::Exhaustive => {
            if ins.len() > 20 {
                return Err("too many exhaustive inputs".into());
            }
            2usize * (1usize << ins.len())
        }
        Inputs::Vectors {
            rows,
            cycles_per_row,
        } => {
            if rows.is_empty() || *cycles_per_row == 0 || rows.iter().any(|r| r.len() != ins.len())
            {
                return Err("invalid input vectors".into());
            }
            rows.len()
                .checked_mul(*cycles_per_row)
                .ok_or("clock cycle overflow")?
        }
    };
    if cycles > c.samples / 4 {
        return Err("need at least four samples per clock cycle".into());
    }
    let trace_count = ins.len() + outs.len() + 4;
    if c.samples
        .checked_mul(trace_count)
        .filter(|n| *n <= 50_000_000)
        .is_none()
    {
        return Err("trace memory limit exceeded".into());
    }
    let n = d.cells.len();
    let mut neighbors = vec![Vec::<(usize, f64)>::new(); n];
    for i in 0..n {
        if cancel.is_some_and(|x| x.load(Ordering::Relaxed)) {
            return Err("cancelled".into());
        }
        for j in i + 1..n {
            let a = &d.cells[i];
            let b = &d.cells[j];
            let z = a.layer.abs_diff(b.layer) as f64 * c.layer_separation;
            if ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + z * z).sqrt() < c.radius {
                let e = kink(a, b, z, c.epsilon_r)?;
                neighbors[i].push((j, e));
                neighbors[j].push((i, e));
            }
        }
    }
    // Original C in-memory layer/object traversal is reverse serialization order.
    let mut order = vec![Vec::new(); d.layers.len()];
    for i in (0..n).rev() {
        order[d.cells[i].layer].push(i);
    }
    order.reverse();
    let mut rng = Rng(c.seed);
    if c.randomize {
        shuffle(&mut order, &mut rng);
    }
    let mut p: Vec<f64> = d
        .cells
        .iter()
        .map(|cell| {
            if cell.function == Function::Fixed {
                (cell.dots[0].charge - cell.dots[1].charge) * 6.241509745e18
            } else {
                0.
            }
        })
        .collect();
    let mut traces: Vec<Trace> = ins
        .iter()
        .chain(&outs)
        .map(|&i| Trace {
            id: d.cells[i].id,
            label: d.cells[i].label.clone(),
            values: Vec::with_capacity(c.samples),
        })
        .collect();
    let mut clocks: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::with_capacity(c.samples));
    let mut unconverged = 0;
    for j in 0..c.samples {
        if cancel.is_some_and(|x| x.load(Ordering::Relaxed)) {
            return Err("cancelled".into());
        }
        if j % 128 == 0 {
            progress(j as f32 / c.samples as f32);
        }
        let phase = 2. * PI * cycles as f64 * j as f64 / c.samples as f64;
        let clock: [f64; 4] = std::array::from_fn(|k| {
            ((c.clock_high - c.clock_low) * c.amplitude * (phase - PI * k as f64 / 2.).cos()
                + (c.clock_high + c.clock_low) / 2.
                + c.clock_shift)
                .clamp(c.clock_low, c.clock_high)
        });
        for k in 0..4 {
            clocks[k].push(clock[k]);
        }
        for (bit, &i) in driven_order.iter().enumerate() {
            p[i] = if match inputs {
                Inputs::Exhaustive => {
                    -(((1usize << bit) as f64 * j as f64 * 12.56637061 / c.samples as f64).sin())
                        > 0.
                }
                Inputs::Vectors { rows, .. } => rows[j * rows.len() / c.samples][bit],
            } {
                1.
            } else {
                -1.
            };
        }
        if c.randomize {
            shuffle(&mut order, &mut rng);
        }
        let mut stable = false;
        for _ in 0..c.max_iterations {
            stable = true;
            for layer in &order {
                for &i in layer {
                    let cell = &d.cells[i];
                    if matches!(cell.function, Function::Input | Function::Fixed) {
                        continue;
                    }
                    let old = p[i];
                    let m = neighbors[i].iter().map(|&(k, e)| e * p[k]).sum::<f64>()
                        / (2. * clock[cell.clock]);
                    if !m.is_finite() {
                        return Err("non-finite polarization intermediate".into());
                    }
                    let new = if m > 1000. {
                        1.
                    } else if m < -1000. {
                        -1.
                    } else if m.abs() < 0.001 {
                        m
                    } else {
                        m / (1. + m * m).sqrt()
                    };
                    p[i] = new;
                    let ok = (new - old).abs() <= c.tolerance;
                    if c.legacy_convergence {
                        stable = ok;
                    } else {
                        stable &= ok;
                    }
                }
            }
            if stable {
                break;
            }
        }
        if !stable {
            unconverged += 1;
        }
        for (trace, &i) in traces.iter_mut().zip(ins.iter().chain(&outs)) {
            trace.values.push(p[i]);
        }
    }
    progress(1.);
    Ok(Simulation {
        dynamics: None,
        traces,
        clocks,
        unconverged,
        samples: c.samples,
    })
}
