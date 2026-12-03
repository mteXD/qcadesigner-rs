//! Explicit expected outputs and deterministic bounded displacement sweeps.
use crate::{
    legacy::{Design, Function},
    sim::{self, Config, Inputs, Simulation},
    Result,
};
use std::io::Write;
#[derive(Debug, Clone)]
pub struct TruthTable {
    pub inputs: Vec<Vec<bool>>,
    pub outputs: Vec<Vec<bool>>,
    pub output_ids: Vec<usize>,
}
fn boolean(s: &str) -> Result<bool> {
    match s.trim() {
        "0" | "-1" => Ok(false),
        "1" | "+1" => Ok(true),
        _ => Err(format!("expected 0/1, got {s}")),
    }
}
impl TruthTable {
    /// Header uses stable document-local cell IDs: c0001,c0003,... . Every input and output required.
    pub fn parse(d: &Design, text: &str) -> Result<Self> {
        let mut lines = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
        let header = lines.next().ok_or("empty truth table")?;
        let ids: Vec<usize> = header
            .split(',')
            .map(|s| {
                s.trim()
                    .strip_prefix('c')
                    .unwrap_or(s.trim())
                    .parse::<usize>()
                    .map_err(|_| format!("invalid cell ID {s}"))
            })
            .collect::<Result<_>>()?;
        let input_ids: Vec<_> = d
            .io(Function::Input)
            .iter()
            .map(|&i| d.cells[i].id)
            .collect();
        let output_ids: Vec<_> = d
            .io(Function::Output)
            .iter()
            .map(|&i| d.cells[i].id)
            .collect();
        if output_ids.is_empty() || ids.len() != input_ids.len() + output_ids.len() {
            return Err("truth table must include each input and output exactly once".into());
        }
        let locate = |id: &usize| {
            let count = ids.iter().filter(|x| *x == id).count();
            if count != 1 {
                Err(format!("missing/duplicate c{id:04}"))
            } else {
                Ok(ids.iter().position(|x| x == id).unwrap())
            }
        };
        let ip: Vec<usize> = input_ids.iter().map(locate).collect::<Result<_>>()?;
        let op: Vec<usize> = output_ids.iter().map(locate).collect::<Result<_>>()?;
        let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
        for line in lines {
            let row: Vec<bool> = line.split(',').map(boolean).collect::<Result<_>>()?;
            if row.len() != ids.len() {
                return Err("wrong truth table row width".into());
            }
            inputs.push(ip.iter().map(|&i| row[i]).collect());
            outputs.push(op.iter().map(|&i| row[i]).collect());
        }
        if inputs.is_empty() {
            return Err("no truth table rows".into());
        }
        Ok(Self {
            inputs,
            outputs,
            output_ids,
        })
    }
}
#[derive(Clone, Debug)]
pub struct Verification {
    pub cycles_per_row: usize,
    pub phase: f64,
    pub threshold: f64,
}
impl Verification {
    pub fn validate(&self) -> Result<()> {
        if self.cycles_per_row == 0
            || !self.phase.is_finite()
            || !(0. ..1.).contains(&self.phase)
            || !self.threshold.is_finite()
            || !(0. ..=1.).contains(&self.threshold)
            || self.threshold == 0.
        {
            return Err("invalid cycles/phase/threshold".into());
        }
        Ok(())
    }
    pub fn verify(&self, s: &Simulation, t: &TruthTable) -> Result<bool> {
        Ok(self.first_failure(s, t)?.is_none())
    }
    pub fn first_failure(&self, s: &Simulation, t: &TruthTable) -> Result<Option<String>> {
        self.validate()?;
        let rows = t.outputs.len();
        for (r, expected) in t.outputs.iter().enumerate() {
            // Last cycle of each input interval; phase in [0,1). Explicitly not latency inference.
            let f = (r as f64
                + (self.cycles_per_row as f64 - 1. + self.phase) / self.cycles_per_row as f64)
                / rows as f64;
            let idx = ((f * s.samples as f64).floor() as usize).min(s.samples - 1);
            for (&id, &bit) in t.output_ids.iter().zip(expected) {
                let v = s.trace(id)?.values[idx];
                if !v.is_finite()
                    || (if bit {
                        v < self.threshold
                    } else {
                        v > -self.threshold
                    })
                {
                    return Ok(Some(format!(
                        "truth row {}, sample {idx}: c{id:04} expected {}, polarization {v:.8}",
                        r + 1,
                        usize::from(bit)
                    )));
                }
            }
        }
        Ok(None)
    }
}
#[derive(Clone, Debug)]
pub struct Sweep {
    pub cells: Vec<usize>,
    pub radius: f64,
    pub step: f64,
    pub max_cases: usize,
}
impl Sweep {
    pub fn offsets(&self) -> Result<Vec<(f64, f64)>> {
        if !self.radius.is_finite()
            || !self.step.is_finite()
            || self.radius < 0.
            || self.step <= 0.
            || self.cells.is_empty()
            || self.max_cases == 0
        {
            return Err("invalid sweep parameters".into());
        }
        let n = (self.radius / self.step + 1e-9).floor();
        if n > 10000. {
            return Err("sweep grid too large".into());
        }
        let n = n as i64;
        let mut offsets = Vec::new();
        for x in -n..=n {
            for y in -n..=n {
                let dx = x as f64 * self.step;
                let dy = y as f64 * self.step;
                if dx.hypot(dy) <= self.radius + 1e-9 {
                    offsets.push((dx, dy));
                    if offsets.len() > self.max_cases / self.cells.len() {
                        return Err(
                            "case limit exceeded; increase step or reduce radius/cells".into()
                        );
                    }
                }
            }
        }
        Ok(offsets)
    }
    pub fn run(
        &self,
        d: &Design,
        c: &Config,
        t: &TruthTable,
        v: &Verification,
        mut w: impl Write,
    ) -> Result<()> {
        let offsets = self.offsets()?;
        v.validate()?;
        for id in &self.cells {
            d.cell(*id)?;
        }
        let inputs = Inputs::Vectors {
            rows: t.inputs.clone(),
            cycles_per_row: v.cycles_per_row,
        };
        let baseline = sim::simulate(d, c, &inputs, None, |_| {})?;
        if !v.verify(&baseline, t)? {
            return Err("unmodified circuit fails truth-table verification: check input hold, sampling phase, threshold and expected outputs".into());
        }
        if baseline.unconverged > 0 {
            return Err(format!(
                "baseline has {} unconverged samples; increase max iterations before sweeping",
                baseline.unconverged
            ));
        }
        writeln!(w, "cell,dx_nm,dy_nm,passed,unconverged,error").map_err(|e| e.to_string())?;
        for &id in &self.cells {
            for &(dx, dy) in &offsets {
                let mut variant = d.clone();
                variant.move_cell(id, dx, dy)?;
                match sim::simulate(&variant, c, &inputs, None, |_| {}) {
                    Ok(s) => {
                        let passed = v.verify(&s, t)? && s.unconverged == 0;
                        writeln!(w, "c{id:04},{dx},{dy},{passed},{},", s.unconverged)
                            .map_err(|e| e.to_string())?;
                    }
                    Err(e) => {
                        writeln!(
                            w,
                            "c{id:04},{dx},{dy},false,,\"{}\"",
                            e.replace('"', "\"\"")
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }
                w.flush().map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}
