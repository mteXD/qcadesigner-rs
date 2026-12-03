//! Selected-cell fields from the QCADesigner-E dissipation trace.
//! Copyright 2002 Konrad Walus. Energy extension MOD_PN+:FST.
use super::*;
pub const HEADERS: [&str; 20] = [
    "time_s",
    "lambda_z_before",
    "lambda_z_after",
    "lambda_z_before_minus_after",
    "lambda_z_equilibrium",
    "euler_delta_lambda_z",
    "lambda_z_equilibrium_minus_after",
    "lambda_x_equilibrium_minus_after",
    "bath_numerator_J",
    "field_left_J",
    "left_W",
    "right_W",
    "clock_W",
    "clock_J",
    "polarization_before",
    "polarization_left_sum",
    "polarization_right_sum",
    "field_J",
    "bath_W",
    "io_W",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagnosticOptions {
    pub cell: usize,
    pub stride: usize,
}

#[derive(Debug, Clone)]
pub struct DiagnosticTrace {
    pub cell: usize,
    pub rows: Vec<[f64; HEADERS.len()]>,
}

impl DiagnosticTrace {
    pub fn write_csv(&self, mut writer: impl Write) -> Result<()> {
        let mut write = || -> std::io::Result<()> {
            writeln!(writer, "cell,{}", HEADERS.join(","))?;
            for row in &self.rows {
                write!(writer, "c{:04}", self.cell)?;
                for value in row {
                    write!(writer, ",{value:.16e}")?;
                }
                writeln!(writer)?;
            }
            writer.flush()
        };
        write().map_err(|e| e.to_string())
    }
}

pub(super) struct Probe {
    target: usize,
    stride: usize,
    last_left: f64,
    last_right: f64,
    pub(super) data: DiagnosticTrace,
}
impl Probe {
    pub(super) fn new(design: &Design, options: DiagnosticOptions, steps: usize) -> Result<Self> {
        if options.stride == 0 {
            return Err("diagnostic stride must be positive".into());
        }
        let count = steps.div_ceil(options.stride);
        if count > 1_000_000 {
            return Err(
                "selected-cell trace exceeds one million rows. Increase the diagnostic stride"
                    .into(),
            );
        }
        let target = design.cell_index(options.cell)?;
        if driven(&design.cells[target]) {
            return Err("selected-cell energy tracing requires a simulated cell, such as a normal cell or output".into());
        }
        Ok(Self {
            target,
            stride: options.stride,
            last_left: 0.,
            last_right: 0.,
            data: DiagnosticTrace {
                cell: options.cell,
                rows: Vec::with_capacity(count),
            },
        })
    }
    pub(super) fn record(&mut self, ctx: DiagnosticStep<'_>) {
        if ctx.index != self.target {
            return;
        }
        let DiagnosticStep {
            sample,
            index,
            design,
            neighbors,
            polarizations,
            before,
            after,
            steady,
            gamma,
            field,
            dt,
            tau,
            bath,
            clock_work,
            io_work,
        } = ctx;
        let x = design.cells[index].x.trunc();
        let (mut left, mut right, mut left_p, mut right_p) = (0., 0., 0., 0.);
        for &(i, coupling) in neighbors {
            let neighbor_x = design.cells[i].x.trunc();
            let p = polarizations[i];
            if neighbor_x < x {
                left += coupling * p;
                left_p += p;
            }
            if neighbor_x > x {
                right += coupling * p;
                right_p += p;
            }
        }
        let left_w = 0.5 * before[2] * (left - self.last_left) / dt;
        let right_w = 0.5 * before[2] * (right - self.last_right) / dt;
        self.last_left = left;
        self.last_right = right;
        if sample.is_multiple_of(self.stride) {
            let delta_z = dt * (-2. * gamma * INV_HBAR * before[1] - (before[2] - steady[2]) / tau);
            self.data.rows.push([
                sample as f64 * dt,
                before[2],
                after[2],
                before[2] - after[2],
                steady[2],
                delta_z,
                steady[2] - after[2],
                steady[0] - after[0],
                bath,
                left,
                left_w,
                right_w,
                clock_work / dt,
                gamma,
                polarizations[index],
                left_p,
                right_p,
                field,
                bath / tau,
                io_work / dt,
            ]);
        }
    }
}

pub(super) struct DiagnosticStep<'a> {
    pub sample: usize,
    pub index: usize,
    pub design: &'a Design,
    pub neighbors: &'a [(usize, f64)],
    pub polarizations: &'a [f64],
    pub before: Vector,
    pub after: Vector,
    pub steady: Vector,
    pub gamma: f64,
    pub field: f64,
    pub dt: f64,
    pub tau: f64,
    pub bath: f64,
    pub clock_work: f64,
    pub io_work: f64,
}
