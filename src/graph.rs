//! Legacy SIMULATION_OUTPUT files (QCADesignerE/src/fileio.c).
use crate::{
    legacy::{Design, Function},
    sim::Simulation,
    Result,
};
use std::io::Write;
#[derive(Debug, Clone)]
pub struct Series {
    pub label: String,
    pub role: u8,
    pub visible: bool,
    pub values: Vec<f64>,
}
#[derive(Debug, Clone)]
pub struct Graph {
    pub samples: usize,
    pub traces: Vec<Series>,
    pub clocks: Vec<Series>,
    bus_layout: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusSegment {
    pub samples: std::ops::Range<usize>,
    pub value: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusWaveform {
    pub name: String,
    pub segments: Vec<BusSegment>,
}

fn bit(p: f64, threshold: f64) -> char {
    if p >= threshold {
        '1'
    } else if p <= -threshold {
        '0'
    } else {
        '?'
    }
}
fn bits_at(traces: &[&Series], sample: usize, threshold: f64) -> String {
    traces
        .iter()
        .map(|t| bit(t.values[sample], threshold))
        .collect()
}
struct Reader<'a> {
    lines: std::iter::Peekable<std::str::Lines<'a>>,
    line: usize,
}
impl<'a> Reader<'a> {
    fn next(&mut self) -> Result<&'a str> {
        self.line += 1;
        self.lines
            .next()
            .map(str::trim)
            .ok_or_else(|| format!("unexpected end of graph at line {}", self.line))
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.next()? != s {
            Err(format!("expected {s} on graph line {}", self.line))
        } else {
            Ok(())
        }
    }
    fn field(&mut self, k: &str) -> Result<&'a str> {
        self.next()?
            .strip_prefix(k)
            .ok_or_else(|| format!("expected {k} on graph line {}", self.line))
    }
    fn number(&mut self, k: &str) -> Result<usize> {
        self.field(k)?
            .parse()
            .map_err(|_| format!("invalid count for {k}"))
    }
    fn series(&mut self, count: usize) -> Result<Series> {
        self.expect("[TRACE]")?;
        let label = self.field("data_labels=")?.to_owned();
        let role = self.number("trace_function=")?;
        if role > 3 {
            return Err(format!("invalid trace role {role}"));
        }
        let visible = match self.field("drawtrace=")? {
            "TRUE" => true,
            "FALSE" => false,
            v => return Err(format!("invalid drawtrace {v}")),
        };
        self.expect("[TRACE_DATA]")?;
        let mut values = Vec::new();
        loop {
            let line = self.next()?;
            if line == "[#TRACE_DATA]" {
                break;
            }
            for word in line.split_whitespace() {
                let x: f64 = word
                    .parse()
                    .map_err(|_| format!("invalid graph value on line {}", self.line))?;
                if !x.is_finite() || values.len() == count {
                    return Err(format!("non-finite or extra sample on line {}", self.line));
                }
                values.push(x);
            }
        }
        if values.len() != count {
            return Err(format!(
                "trace {label} has {} of {count} samples",
                values.len()
            ));
        }
        self.expect("[#TRACE]")?;
        Ok(Series {
            label,
            role: role as u8,
            visible,
            values,
        })
    }
}
impl Graph {
    pub fn parse(text: &str) -> Result<Self> {
        let mut r = Reader {
            lines: text.trim().lines().peekable(),
            line: 0,
        };
        r.expect("[SIMULATION_OUTPUT]")?;
        r.expect("[SIMULATION_DATA]")?;
        let samples = r.number("number_samples=")?;
        let count = r.number("number_of_traces=")?;
        if samples == 0 || count.saturating_add(4).saturating_mul(samples) > 50_000_000 {
            return Err("invalid graph dimensions".into());
        }
        r.expect("[TRACES]")?;
        let traces = (0..count)
            .map(|_| r.series(samples))
            .collect::<Result<_>>()?;
        r.expect("[#TRACES]")?;
        r.expect("[CLOCKS]")?;
        let clocks = (0..4).map(|_| r.series(samples)).collect::<Result<_>>()?;
        r.expect("[#CLOCKS]")?;
        r.expect("[#SIMULATION_DATA]")?;
        let mut bus_layout = String::new();
        if r.lines
            .peek()
            .is_some_and(|s| s.trim() == "[TYPE:BUS_LAYOUT]")
        {
            loop {
                let line = r.next()?;
                bus_layout.push_str(line);
                bus_layout.push('\n');
                if line == "[#TYPE:BUS_LAYOUT]" {
                    break;
                }
            }
        }
        r.expect("[#SIMULATION_OUTPUT]")?;
        if r.lines.any(|l| !l.trim().is_empty()) {
            return Err("unexpected trailing graph data".into());
        }
        Ok(Self {
            samples,
            traces,
            clocks,
            bus_layout,
        })
    }
    pub fn from_simulation(s: &Simulation, design: &Design) -> Result<Self> {
        let traces: Vec<Series> = s
            .traces
            .iter()
            .map(|t| {
                let c = design.cell(t.id)?;
                Ok(Series {
                    label: t.label.clone(),
                    role: if c.function == Function::Input { 1 } else { 2 },
                    visible: true,
                    values: t.values.clone(),
                })
            })
            .collect::<Result<_>>()?;
        let clocks = s
            .clocks
            .iter()
            .enumerate()
            .map(|(k, values)| Series {
                label: format!("CLOCK {k}"),
                role: 3,
                visible: true,
                values: values.clone(),
            })
            .collect();
        // Inactive vector inputs can be absent from the waveform. Translate bus indices
        // via cell IDs so that surviving members continue to point to the right trace.
        let mut bus_layout = String::from("[TYPE:BUS_LAYOUT]\n");
        for bus in design.buses()? {
            let role = if bus.function == Function::Input {
                1
            } else {
                2
            };
            let ids: Vec<_> = s
                .traces
                .iter()
                .zip(&traces)
                .filter(|(_, t)| t.role == role)
                .map(|(t, _)| t.id)
                .collect();
            let members: Vec<_> = bus
                .members
                .iter()
                .filter_map(|id| ids.iter().position(|v| v == id))
                .map(|i| i.to_string())
                .collect();
            if !members.is_empty() {
                bus_layout.push_str(&format!("[TYPE:BUS]\npszName={}\nbus_function={role}\n[BUS_DATA]\n{}\n[#BUS_DATA]\n[#TYPE:BUS]\n",bus.name,members.join(" ")));
            }
        }
        bus_layout.push_str("[#TYPE:BUS_LAYOUT]\n");
        Ok(Self {
            samples: s.samples,
            traces,
            clocks,
            bus_layout,
        })
    }
    fn bus_traces(&self) -> Result<Vec<(String, Vec<&Series>)>> {
        let lines: Vec<_> = self.bus_layout.lines().map(str::to_owned).collect();
        crate::legacy::decode_buses(&lines)?
            .into_iter()
            .map(|bus| {
                let role = if bus.function == Function::Input {
                    1
                } else {
                    2
                };
                let signals: Vec<_> = self.traces.iter().filter(|t| t.role == role).collect();
                let bits =
                    bus.members
                        .into_iter()
                        .map(|index| {
                            signals.get(index).copied().ok_or_else(|| {
                                format!("out-of-range bit {index} in bus {}", bus.name)
                            })
                        })
                        .collect::<Result<_>>()?;
                Ok((bus.name, bits))
            })
            .collect()
    }

    /// Resolve bus bits against input/output trace order at one recorded sample.
    pub fn bus_values(&self, sample: usize, threshold: f64) -> Result<Vec<(String, String)>> {
        self.validate_bus_window(sample..sample.saturating_add(1), threshold)?;
        Ok(self
            .bus_traces()?
            .into_iter()
            .map(|(name, traces)| (name, bits_at(&traces, sample, threshold)))
            .collect())
    }

    /// Coalesce equal bus values over half-open sample intervals.
    pub fn bus_waveforms(
        &self,
        range: std::ops::Range<usize>,
        threshold: f64,
    ) -> Result<Vec<BusWaveform>> {
        self.validate_bus_window(range.clone(), threshold)?;
        self.bus_traces()?
            .into_iter()
            .map(|(name, traces)| {
                let mut segments: Vec<BusSegment> = Vec::new();
                let mut current = String::with_capacity(traces.len());
                for s in range.clone() {
                    current.clear();
                    current.extend(traces.iter().map(|t| bit(t.values[s], threshold)));
                    if let Some(last) = segments.last_mut() {
                        if last.value == current {
                            last.samples.end = s + 1;
                            continue;
                        }
                    }
                    segments.push(BusSegment {
                        samples: s..s + 1,
                        value: current.clone(),
                    });
                }
                Ok(BusWaveform { name, segments })
            })
            .collect()
    }
    fn validate_bus_window(&self, range: std::ops::Range<usize>, threshold: f64) -> Result<()> {
        if range.is_empty()
            || range.end > self.samples
            || !threshold.is_finite()
            || threshold <= 0.
            || threshold > 1.
        {
            return Err("invalid bus sample range or polarization threshold".into());
        }
        Ok(())
    }

    pub fn write(&self, mut w: impl Write) -> Result<()> {
        let run = || -> std::io::Result<()> {
            writeln!(
                w,
                "[SIMULATION_OUTPUT]\n[SIMULATION_DATA]\nnumber_samples={}\nnumber_of_traces={}",
                self.samples,
                self.traces.len()
            )?;
            for (tag, series) in [("TRACES", &self.traces), ("CLOCKS", &self.clocks)] {
                writeln!(w, "[{tag}]")?;
                for t in series {
                    writeln!(
                        w,
                        "[TRACE]\ndata_labels={}\ntrace_function={}\ndrawtrace={}\n[TRACE_DATA]",
                        t.label,
                        t.role,
                        if t.visible { "TRUE" } else { "FALSE" }
                    )?;
                    for chunk in t.values.chunks(10) {
                        for v in chunk {
                            write!(w, "{v:.17e} ")?;
                        }
                        writeln!(w)?;
                    }
                    writeln!(w, "[#TRACE_DATA]\n[#TRACE]")?;
                }
                writeln!(w, "[#{tag}]")?;
            }
            writeln!(
                w,
                "[#SIMULATION_DATA]\n{}[#SIMULATION_OUTPUT]",
                self.bus_layout
            )?;
            w.flush()
        };
        let mut run = run;
        run().map_err(|e| e.to_string())
    }
    pub fn write_csv(&self, mut w: impl Write) -> Result<()> {
        let mut run = || -> std::io::Result<()> {
            write!(w, "sample")?;
            for (i, t) in self.traces.iter().enumerate() {
                write!(w, ",\"trace{}:{}\"", i + 1, t.label.replace('"', "\"\""))?;
            }
            for k in 0..4 {
                write!(w, ",clock{k}")?;
            }
            writeln!(w)?;
            for i in 0..self.samples {
                write!(w, "{i}")?;
                for t in self.traces.iter().chain(&self.clocks) {
                    write!(w, ",{:.12e}", t.values[i])?;
                }
                writeln!(w)?;
            }
            w.flush()
        };
        run().map_err(|e| e.to_string())
    }
}
