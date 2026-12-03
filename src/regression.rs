//! Strict, ID-aligned numerical regression for the simulator's unquoted numeric CSV schema.
use crate::Result;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct Waveform {
    pub columns: BTreeMap<String, Vec<f64>>,
    pub samples: usize,
}
impl Waveform {
    /// Requires contiguous zero-based samples, unique columns, rectangular finite data.
    /// Quoting is intentionally unsupported: simulator IDs never require CSV escaping.
    pub fn parse(text: &str) -> Result<Self> {
        let mut lines = text.lines();
        let header = lines.next().ok_or("empty CSV")?;
        let names: Vec<_> = header.split(',').collect();
        if names.len() < 2 || names[0] != "sample" {
            return Err("CSV must start with sample and contain traces".into());
        }
        let mut seen = BTreeSet::new();
        for name in &names {
            if name.is_empty() || name.trim() != *name || name.contains('"') || !seen.insert(*name)
            {
                return Err(format!("invalid/duplicate column {name:?}"));
            }
        }
        let mut columns: BTreeMap<String, Vec<f64>> = names[1..]
            .iter()
            .map(|s| (s.to_string(), Vec::new()))
            .collect();
        let mut samples = 0;
        for line in lines {
            let fields: Vec<_> = line.split(',').collect();
            if fields.len() != names.len() || fields[0] != samples.to_string() {
                return Err(format!(
                    "row {}: width or sample index mismatch",
                    samples + 2
                ));
            }
            for (name, field) in names[1..].iter().zip(&fields[1..]) {
                let value: f64 = field
                    .parse()
                    .map_err(|_| format!("sample {samples}, {name}: invalid number {field:?}"))?;
                if !value.is_finite() {
                    return Err(format!("sample {samples}, {name}: non-finite value"));
                }
                columns.get_mut(*name).unwrap().push(value);
            }
            samples += 1;
        }
        if samples == 0 {
            return Err("CSV has no samples".into());
        }
        Ok(Self { columns, samples })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Tolerance {
    pub absolute: f64,
    pub relative: f64,
}
impl Tolerance {
    pub const EXACT: Self = Self {
        absolute: 0.,
        relative: 0.,
    };
    pub fn validate(self) -> Result<()> {
        if !self.absolute.is_finite()
            || !self.relative.is_finite()
            || self.absolute < 0.
            || self.relative < 0.
        {
            return Err("tolerances must be finite and nonnegative".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Inputs,
    Clocks,
    Settled,
    Outputs,
}

#[derive(Debug)]
pub struct Comparison {
    pub category: Category,
    pub compared: usize,
    pub failures: usize,
    pub max_absolute: f64,
    pub worst_sample: usize,
    pub worst_column: String,
    pub first_failure: Option<String>,
}
impl Comparison {
    pub fn ensure_matches(&self) -> Result<()> {
        if self.failures == 0 {
            return Ok(());
        }
        Err(format!(
            "{:?}: {}/{} values differ; max absolute {:.17e} at sample {}, column {}; {}",
            self.category,
            self.failures,
            self.compared,
            self.max_absolute,
            self.worst_sample,
            self.worst_column,
            self.first_failure.as_deref().unwrap_or("")
        ))
    }
}

/// Compare an explicit nonempty category selection. `rows=None` selects the complete waveform;
/// settled comparisons must supply scientifically chosen sample indices (no inferred latency).
/// Schema and sample count must match even when only a subset is compared.
pub fn compare(
    reference: &Waveform,
    actual: &Waveform,
    category: Category,
    columns: &[String],
    rows: Option<&[usize]>,
    tolerance: Tolerance,
) -> Result<Comparison> {
    tolerance.validate()?;
    for waveform in [reference, actual] {
        if waveform.samples == 0
            || waveform
                .columns
                .values()
                .any(|v| v.len() != waveform.samples || v.iter().any(|x| !x.is_finite()))
        {
            return Err("invalid waveform dimensions or non-finite data".into());
        }
    }
    if reference.samples != actual.samples || reference.columns.keys().ne(actual.columns.keys()) {
        return Err(format!(
            "{category:?}: waveform schema/sample count mismatch"
        ));
    }
    if columns.is_empty() || columns.iter().collect::<BTreeSet<_>>().len() != columns.len() {
        return Err("comparison columns must be nonempty and unique".into());
    }
    let indices: Vec<usize> = rows.map_or_else(|| (0..reference.samples).collect(), |r| r.to_vec());
    if indices.is_empty()
        || indices.iter().copied().collect::<BTreeSet<_>>().len() != indices.len()
        || indices.iter().any(|&i| i >= reference.samples)
        || (category == Category::Settled && rows.is_none())
    {
        return Err("invalid/empty sample selection; settled requires explicit samples".into());
    }
    let mut report = Comparison {
        category,
        compared: 0,
        failures: 0,
        max_absolute: 0.,
        worst_sample: 0,
        worst_column: String::new(),
        first_failure: None,
    };
    for name in columns {
        let expected = reference
            .columns
            .get(name)
            .ok_or_else(|| format!("missing column {name}"))?;
        let observed = &actual.columns[name];
        for &sample in &indices {
            let (e, a) = (expected[sample], observed[sample]);
            let error = (a - e).abs();
            let bound = tolerance.absolute + tolerance.relative * e.abs();
            report.compared += 1;
            if error > report.max_absolute || report.worst_column.is_empty() {
                report.max_absolute = error;
                report.worst_sample = sample;
                report.worst_column = name.clone();
            }
            if error > bound {
                report.failures += 1;
                report.first_failure.get_or_insert_with(|| format!("sample {sample}, {name}: expected {e:.17e}, actual {a:.17e}, error {error:.17e}, allowed {bound:.17e}"));
            }
        }
    }
    Ok(report)
}
