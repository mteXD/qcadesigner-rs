//! Time-dependent engines translated from coherence_vector.c and coherence_vector_energy.c.
//! Copyright 2002 Konrad Walus. Energy extension MOD_PN+:FST. See licenses/UPSTREAM-NOTICES.
use crate::{
    legacy::{Cell, Design, Function},
    sim::{shuffle, Config, Inputs, Rng, Simulation, Trace},
    Result,
};
use std::{
    f64::consts::PI,
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
};

mod diagnostics;
pub use diagnostics::{DiagnosticOptions, DiagnosticTrace};

const HALF_Q: f64 = 0.801088231e-19;
const INV_Q: f64 = 6.241509745e18;
const Q: f64 = 1.602176462e-19;
const HBAR: f64 = 1.05457266e-34;
const INV_HBAR: f64 = 9.48252e33;
const KB: f64 = 1.381e-23;
// The energy translation unit locally redefines PI, and both engines use truncated TWO_PI.
#[allow(clippy::approx_constant)]
const ENERGY_PI: f64 = 3.14159;
#[allow(clippy::approx_constant)]
const TWO_PI_C: f64 = 6.283185;
const FOUR_PI_C: f64 = 12.56637061;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    Gaussian,
    Cosine,
    Ramp,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Euler,
    ComponentRk4,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dynamics {
    pub energy: bool,
    pub dt: f64,
    pub duration: f64,
    pub relaxation: f64,
    pub temperature: f64,
    pub period: f64,
    pub input_period: f64,
    pub slope: f64,
    pub zero_mode: bool,
    pub clock: Clock,
    pub method: Method,
    pub diagnostic: Option<DiagnosticOptions>,
}
impl Dynamics {
    pub fn new(energy: bool) -> Self {
        Self {
            energy,
            dt: 1e-16,
            duration: if energy { 5e-11 } else { 7e-11 },
            relaxation: 1e-15,
            temperature: 1.,
            period: 4e-12,
            input_period: 4e-12,
            slope: 1e-12,
            zero_mode: true,
            clock: Clock::Gaussian,
            method: Method::Euler,
            diagnostic: None,
        }
    }
    fn ticks(&self, t: f64) -> Result<usize> {
        let count = (t / self.dt).ceil();
        if !(1.0..=1e8).contains(&count) {
            return Err("invalid duration/period or time step (limit 100 million steps)".into());
        }
        Ok(count as usize)
    }
}
#[derive(Debug, Clone, Default)]
pub struct Energy {
    pub bath: f64,
    pub clock: f64,
    pub io: f64,
}
impl Energy {
    fn add(&mut self, other: &Self) {
        self.bath += other.bath;
        self.clock += other.clock;
        self.io += other.io;
    }
    pub fn balance(&self) -> f64 {
        self.bath + self.clock + self.io
    }
}
#[derive(Debug, Clone)]
pub struct RunInfo {
    pub steps: usize,
    pub dt: f64,
    pub stride: usize,
    /// Per-cycle totals in joules. First retained upstream cycle index is 2.
    pub cycles: Option<Vec<Energy>>,
    /// Complete cycles by cell, including cells excluded from the circuit total.
    pub cells: Vec<CellEnergy>,
    pub diagnostic: Option<DiagnosticTrace>,
}
#[derive(Debug, Clone)]
pub struct CellEnergy {
    pub id: usize,
    pub included: bool,
    pub cycles: Vec<Energy>,
}
impl RunInfo {
    pub fn write_cell_energy(&self, mut w: impl Write) -> Result<()> {
        self.cycles.as_ref().ok_or("energy engine required")?;
        let mut write = || -> std::io::Result<()> {
            writeln!(w, "cell,cycle,included,bath_eV,clock_eV,io_eV,balance_eV")?;
            for cell in &self.cells {
                for (i, energy) in cell.cycles.iter().enumerate() {
                    writeln!(
                        w,
                        "c{:04},{},{},{:.12e},{:.12e},{:.12e},{:.12e}",
                        cell.id,
                        i + 2,
                        cell.included,
                        energy.bath / Q,
                        energy.clock / Q,
                        energy.io / Q,
                        energy.balance() / Q
                    )?;
                }
            }
            w.flush()
        };
        write().map_err(|e| e.to_string())
    }

    pub fn write_energy(&self, mut w: impl Write) -> Result<()> {
        let cycles = self.cycles.as_ref().ok_or("energy engine required")?;
        writeln!(w, "cycle,bath_eV,clock_eV,io_eV,balance_eV").map_err(|e| e.to_string())?;
        for (i, e) in cycles.iter().enumerate() {
            writeln!(
                w,
                "{},{:.12e},{:.12e},{:.12e},{:.12e}",
                i + 2,
                e.bath / Q,
                e.clock / Q,
                e.io / Q,
                e.balance() / Q
            )
            .map_err(|e| e.to_string())?;
        }
        w.flush().map_err(|e| e.to_string())
    }
}
fn cell_polarization(z: f64) -> f64 {
    ((HALF_Q * z + HALF_Q) - (HALF_Q - HALF_Q * z)) * INV_Q
}
fn coupling(a: &Cell, b: &Cell, z: f64, eps: f64, pi: f64) -> Result<f64> {
    let factor = 1. / (4. * pi * 8.8541878e-12 * eps);
    let mut same = 0.;
    let mut diff = 0.;
    for (i, x) in a.dots.iter().enumerate() {
        for (j, y) in b.dots.iter().enumerate() {
            let distance = ((x.x - y.x).powi(2) + (x.y - y.y).powi(2) + z * z).sqrt() * 1e-9;
            let sign = if (i + j) % 2 == 0 { 1. } else { -1. };
            let term = factor * (sign * HALF_Q * HALF_Q) / distance;
            same += term;
            diff -= term;
        }
    }
    let e = diff - same;
    if !e.is_finite() {
        return Err(format!(
            "invalid dot separation for {} and {}",
            a.identifier(),
            b.identifier()
        ));
    }
    Ok(e)
}

struct Clocks<'a> {
    d: &'a Dynamics,
    config: &'a Config,
    steps: usize,
    period: usize,
    frequency: f64,
    zero: [bool; 4],
}
impl Clocks<'_> {
    fn at(&mut self, sample: usize, zone: usize) -> f64 {
        let c = self.config;
        let span = c.clock_high - c.clock_low;
        let mid = (c.clock_high + c.clock_low) * 0.5;
        let value = if self.d.energy {
            let phase = (sample + self.period - zone * (self.period >> 2)) % self.period;
            let half = self.period >> 1;
            if phase <= 1 {
                self.zero[zone] = true;
            }
            if phase == half || phase == half + 1 {
                self.zero[zone] = false;
            }
            let rising = phase < half;
            let t = if rising { phase } else { phase - half };
            match self.d.clock {
                Clock::Cosine => {
                    mid + span
                        * (TWO_PI_C * phase as f64 / self.period as f64
                            - ENERGY_PI * zone as f64 * 0.5)
                            .cos()
                }
                Clock::Ramp => {
                    let delta = (span / self.d.slope * self.d.dt) * t as f64;
                    if rising {
                        c.clock_low + delta
                    } else {
                        c.clock_high - delta
                    }
                }
                Clock::Gaussian => {
                    let tail = if t <= 1 {
                        1.
                    } else {
                        (-0.5 * (t as f64 / (self.d.slope / (3. * self.d.dt))).powi(2)).exp()
                    };
                    if rising {
                        c.clock_high - span * tail
                    } else {
                        c.clock_low + span * tail
                    }
                }
            }
        } else {
            mid + span
                * c.amplitude
                * (self.frequency * sample as f64 / self.steps as f64 - PI * zone as f64 * 0.5)
                    .cos()
        };
        (value + c.clock_shift).clamp(c.clock_low, c.clock_high)
    }
}

#[derive(Default, Clone)]
struct Meter {
    old_gamma: f64,
    old_field: f64,
    next_clock: f64,
    index: isize,
    running: Energy,
    complete: Vec<Energy>,
}
impl Meter {
    fn step(&mut self, next: f64, mid: f64, delta: Energy) {
        if self.next_clock < mid && next > mid {
            if self.index >= 2 {
                self.complete.push(self.running.clone());
            }
            self.index = if self.index < 0 { 1 } else { self.index + 1 };
            self.running = Energy::default();
        }
        self.running.add(&delta);
        self.next_clock = next;
    }
}

type Vector = [f64; 3];
fn equilibrium(field: f64, gamma: f64, temp: f64) -> Vector {
    let magnitude = (2. * gamma).hypot(field);
    let thermal = (gamma.hypot(0.5 * field) / (temp * KB)).tanh();
    [
        -2. * gamma / magnitude * thermal,
        0.,
        field / magnitude * thermal,
    ]
}
fn advance(v: Vector, f: f64, g: f64, ss: Vector, d: &Dynamics) -> Vector {
    let [x, y, z] = v;
    let tau = d.relaxation;
    let (sx, sz) = if d.energy {
        (
            f * y * INV_HBAR - (x - ss[0]) / tau,
            -2. * g * INV_HBAR * y - (z - ss[2]) / tau,
        )
    } else {
        let mag = (2. * g).hypot(f) * INV_HBAR;
        let thermal = (HBAR / (KB * d.temperature) * mag).tanh();
        (
            -(2. * g * INV_HBAR / mag * thermal + x) / tau + f * y * INV_HBAR,
            (f * thermal + mag * (2. * g * tau * y - HBAR * z)) / (tau * HBAR * mag),
        )
    };
    let sy = INV_HBAR * (f * x + 2. * g * z) - y / tau;
    std::array::from_fn(|i| {
        let k1 = d.dt * [sx, sy, sz][i];
        if d.method == Method::Euler {
            return v[i] + k1;
        }
        // C advances each component separately, freezing the other two. Each
        // slope has diagonal derivative -1/tau during these four stages.
        let decay = d.dt / tau;
        let k2 = k1 - decay * k1 * 0.5;
        let k3 = k1 - decay * k2 * 0.5;
        let k4 = k1 - decay * k3;
        v[i] + k1 / 6. + k2 / 3. + k3 / 3. + k4 / 6.
    })
}
fn driven(c: &Cell) -> bool {
    matches!(c.function, Function::Fixed | Function::Input)
}
fn field(neighbors: &[(usize, f64)], p: &[f64]) -> f64 {
    neighbors.iter().map(|&(j, e)| e * p[j]).sum()
}

pub fn simulate(
    design: &Design,
    c: &Config,
    d: &Dynamics,
    inputs: &Inputs,
    cancel: Option<&AtomicBool>,
    mut progress: impl FnMut(f32),
) -> Result<Simulation> {
    c.validate()?;
    for (key, v) in [
        ("time step", d.dt),
        ("duration", d.duration),
        ("temperature", d.temperature),
        ("relaxation", d.relaxation),
        ("clock period", d.period),
        ("input period", d.input_period),
        ("clock slope", d.slope),
    ] {
        if !v.is_finite() || v <= 0. {
            return Err(format!("{key} must be positive and finite"));
        }
    }
    let steps = d.ticks(d.duration)?;
    if d.diagnostic.is_some() && !d.energy {
        return Err("selected-cell energy tracing requires the energy engine".into());
    }
    let mut probe = d
        .diagnostic
        .map(|options| diagnostics::Probe::new(design, options, steps))
        .transpose()?;

    let period = if d.energy { d.ticks(d.period)? } else { 4 };
    let input_period = if d.energy {
        d.ticks(d.input_period)?
    } else {
        1
    };
    if period < 4 {
        return Err("need at least four steps per clock period".into());
    }
    let ins = design.io(Function::Input);
    let outs = design.io(Function::Output);
    if outs.is_empty() {
        return Err("circuit has no outputs".into());
    }
    let bits = match inputs {
        Inputs::Exhaustive => design.exhaustive_order(Function::Input)?,
        Inputs::Vectors { .. } => Vec::new(),
    };
    let frequency = match inputs {
        Inputs::Exhaustive if ins.len() > 20 => return Err("too many exhaustive inputs".into()),
        Inputs::Exhaustive => (1usize << ins.len()) as f64 * FOUR_PI_C,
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
                .ok_or("vector cycle overflow")? as f64
                * TWO_PI_C
        }
    };
    let cancelled = || -> Result<()> {
        if cancel.is_some_and(|x| x.load(Ordering::Relaxed)) {
            Err("cancelled".into())
        } else {
            Ok(())
        }
    };
    let mut clocks = Clocks {
        d,
        config: c,
        steps,
        period,
        frequency,
        zero: [false; 4],
    };
    // Match C's plotting interval, emitting only actual recorded samples (no padded tail).
    let stride = steps.div_ceil(3000);
    let count = steps.div_ceil(stride);
    let n = design.cells.len();
    if count.saturating_mul(ins.len() + outs.len() + 4) > 50_000_000
        || (d.energy && n.saturating_mul(steps.div_ceil(period)) > 10_000_000)
    {
        return Err("trace/energy memory limit exceeded".into());
    }
    let mut traces: Vec<_> = ins
        .iter()
        .chain(&outs)
        .map(|&i| Trace {
            id: design.cells[i].id,
            label: design.cells[i].label.clone(),
            values: Vec::with_capacity(count),
        })
        .collect();
    let recorded: [Vec<f64>; 4] = std::array::from_fn(|k| {
        (0..steps)
            .step_by(stride)
            .map(|s| clocks.at(s, k))
            .collect()
    });
    let mut order = vec![Vec::new(); design.layers.len()];
    for (i, cell) in design.cells.iter().enumerate().rev() {
        order[cell.layer].push(i);
    }
    order.reverse();
    let mut neighbors = vec![Vec::new(); n];
    for (i, a) in design.cells.iter().enumerate() {
        cancelled()?;
        for &j in order.iter().flatten() {
            if i == j {
                continue;
            }
            let b = &design.cells[j];
            let z = a.layer.abs_diff(b.layer) as f64 * c.layer_separation;
            if ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + z * z).sqrt() < c.radius {
                neighbors[i].push((
                    j,
                    coupling(a, b, z, c.epsilon_r, if d.energy { ENERGY_PI } else { PI })?,
                ));
            }
        }
    }
    let mut rng = Rng(c.seed);
    if c.randomize {
        shuffle(&mut order, &mut rng);
    }
    let mut p: Vec<_> = design
        .cells
        .iter()
        .map(|a| (a.dots[0].charge - a.dots[1].charge) * INV_Q)
        .collect();
    for (b, &i) in ins.iter().enumerate() {
        p[i] = cell_polarization(if matches!(inputs,Inputs::Vectors{rows,..} if rows[0][b]) {
            1.
        } else {
            -1.
        });
    }
    let mut state = vec![[0.; 3]; n];
    for pass in 0..100_000 {
        cancelled()?;
        let mut stable = true;
        for layer in &order {
            let mut cells = layer.iter();
            while let Some(&i) = cells.next() {
                let a = &design.cells[i];
                // Upstream increments j twice after a driven cell in the initial sweep.
                if driven(a) {
                    cells.next();
                    continue;
                }
                let mut next = equilibrium(
                    field(&neighbors[i], &p),
                    recorded[a.clock][0],
                    d.temperature,
                );
                if d.energy {
                    next[0] = -next[0];
                    next[2] = -next[2];
                }
                stable = (0..3).all(|k| (state[i][k] - next[k]).abs() <= 1e-7);
                state[i] = next;
                p[i] = cell_polarization(next[2]);
            }
        }
        if stable {
            break;
        }
        if pass == 99_999 {
            return Err("initial steady state failed to converge".into());
        }
    }
    let mut meters: Vec<_> = design
        .cells
        .iter()
        .map(|a| Meter {
            index: if a.clock == 0 { 1 } else { -1 },
            ..Meter::default()
        })
        .collect();
    for s in 0..steps {
        if s % 128 == 0 {
            cancelled()?;
            progress(s as f32 / steps as f32);
        }
        match inputs {
            Inputs::Vectors { rows, .. } => {
                let row = &rows[s * rows.len() / steps];
                for (b, &i) in ins.iter().enumerate() {
                    p[i] = cell_polarization(if row[b] { 1. } else { -1. });
                }
            }
            Inputs::Exhaustive => {
                for (b, &i) in bits.iter().enumerate() {
                    let k = design.cells[i].clock;
                    let value = if d.energy {
                        let length = input_period * (2usize << b);
                        if d.zero_mode && clocks.zero[k] {
                            0.
                        } else if (s + k * (period >> 2)) % length < length / 2 {
                            -1.
                        } else {
                            1.
                        }
                    } else if -(((1usize << b) as f64 * s as f64) * (FOUR_PI_C / steps as f64))
                        .sin()
                        > 0.
                    {
                        1.
                    } else {
                        -1.
                    };
                    p[i] = cell_polarization(value);
                }
            }
        }
        let gamma: [f64; 4] = std::array::from_fn(|k| clocks.at(s, k));
        if c.randomize {
            shuffle(&mut order, &mut rng);
        }
        for &i in order.iter().flatten() {
            let a = &design.cells[i];
            if driven(a) {
                continue;
            }
            let g = gamma[a.clock];
            let f = field(&neighbors[i], &p);
            let ss = equilibrium(f, g, d.temperature);
            let old = state[i];
            let next = advance(old, f, g, ss, d);
            if next.iter().any(|v| !v.is_finite()) || next[2].abs() > 1. {
                return Err(format!(
                    "divergence at integration step {s}, {}: reduce time step",
                    a.identifier()
                ));
            }
            if d.energy {
                let m = &mut meters[i];
                let bath = 0.5 * (-2. * g * (ss[0] - next[0]) + f * (ss[2] - next[2]));
                let delta = Energy {
                    bath: bath * d.dt / d.relaxation,
                    clock: -next[0] * (g - m.old_gamma),
                    io: 0.5 * old[2] * (f - m.old_field),
                };
                if let Some(probe) = &mut probe {
                    probe.record(diagnostics::DiagnosticStep {
                        sample: s,
                        index: i,
                        design,
                        neighbors: &neighbors[i],
                        polarizations: &p,
                        before: old,
                        after: next,
                        steady: ss,
                        gamma: g,
                        field: f,
                        dt: d.dt,
                        tau: d.relaxation,
                        bath,
                        clock_work: delta.clock,
                        io_work: delta.io,
                    });
                }
                m.step(
                    gamma[(a.clock + 1) % 4],
                    (c.clock_low + c.clock_high) * 0.5,
                    delta,
                );
                m.old_gamma = g;
                m.old_field = f;
            }
            state[i] = next;
        }
        for (i, a) in design.cells.iter().enumerate() {
            if !driven(a) {
                p[i] = cell_polarization(state[i][2]);
            }
        }
        if s % stride == 0 {
            for (t, &i) in traces.iter_mut().zip(ins.iter().chain(&outs)) {
                t.values.push(p[i]);
            }
        }
    }
    let mut cells = Vec::new();
    let cycles = d.energy.then(|| {
        let mut totals = Vec::<Energy>::new();
        for (a, mut meter) in design.cells.iter().zip(meters) {
            if driven(a) {
                continue;
            }
            if a.clock == 0 {
                meter.complete.pop();
            }
            let included = !a.ignore_energy;
            if included {
                totals.resize_with(totals.len().max(meter.complete.len()), Energy::default);
                for (total, energy) in totals.iter_mut().zip(&meter.complete) {
                    total.add(energy);
                }
            }
            cells.push(CellEnergy {
                id: a.id,
                included,
                cycles: meter.complete,
            });
        }
        totals
    });
    progress(1.);
    Ok(Simulation {
        traces,
        clocks: recorded,
        samples: count,
        unconverged: 0,
        dynamics: Some(RunInfo {
            steps,
            dt: d.dt,
            stride,
            cycles,
            cells,
            diagnostic: probe.map(|probe| probe.data),
        }),
    })
}
