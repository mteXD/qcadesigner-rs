//! Standalone drawing labels follow QCADLabel.c and QCADDesignObject.c.
//! Copyright 2002 Konrad Walus. See licenses/UPSTREAM-NOTICES.
use super::*;

const REGION: &str = "qcadesigner_rs.clock_region";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Bounds {
    pub(super) fn validate(self) -> Result<()> {
        if ![
            self.x,
            self.y,
            self.width,
            self.height,
            self.x + self.width,
            self.y + self.height,
        ]
        .into_iter()
        .all(f64::is_finite)
            || self.width <= 0.
            || self.height <= 0.
            || self.x + self.width <= self.x
            || self.y + self.height <= self.y
        {
            return Err("expected finite bounds with positive width and height".into());
        }
        Ok(())
    }
    pub fn contains(self, x: f64, y: f64) -> bool {
        (self.x..=self.x + self.width).contains(&x) && (self.y..=self.y + self.height).contains(&y)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnnotationKind {
    Label { text: String, rgb: [u16; 3] },
    ClockRegion { phase: usize },
    Substrate { spacing: f64 },
    Ruler { rgb: [u16; 3] },
}

#[derive(Debug, Clone)]
pub struct Annotation {
    pub bounds: Bounds,
    pub kind: AnnotationKind,
    pub visible: bool,
    range: std::ops::Range<usize>,
    pub(super) layer_start: usize,
}

pub(super) fn parse_layer(
    lines: &[String],
    range: std::ops::Range<usize>,
    output: &mut Vec<Annotation>,
) {
    let stop = range.end - 1;
    let layer = &lines[range.start + 1..stop];
    let visible = field(layer, "status") != Some("2");
    let layer_type = field(layer, "type");
    let mut i = range.start + 1;
    while i < stop {
        let line = lines[i].trim();
        if let Some(tag) = line
            .strip_prefix("[TYPE:")
            .and_then(|s| s.strip_suffix(']'))
        {
            let Ok(last) = end(lines, i, tag) else {
                break;
            };
            if last >= stop {
                break;
            }
            if layer_type == Some("3") && tag == "QCADLabel" {
                let body = &lines[i + 1..last];
                if let Ok(bounds) = parse_bounds(body) {
                    let rgb = ["clr.red", "clr.green", "clr.blue"].map(|key| {
                        field(body, key)
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(u16::MAX)
                    });
                    output.push(Annotation {
                        bounds,
                        kind: AnnotationKind::Label {
                            text: field(body, "psz").unwrap_or("").to_owned(),
                            rgb,
                        },
                        visible,
                        range: i..last + 1,
                        layer_start: range.start,
                    });
                }
            }
            if layer_type == Some("0") && tag == "QCADSubstrate" {
                let record = &lines[i..=last];
                if let (Some(bounds), Some(spacing)) = (
                    substrate::parse_geometry(record),
                    substrate::grid_spacing(record),
                ) {
                    output.push(Annotation {
                        bounds,
                        kind: AnnotationKind::Substrate { spacing },
                        visible,
                        range: i..last + 1,
                        layer_start: range.start,
                    });
                }
            }
            if tag == "QCADRuler" {
                if let Some((bounds, rgb)) = ruler::parse(&lines[i..=last]) {
                    output.push(Annotation {
                        bounds,
                        kind: AnnotationKind::Ruler { rgb },
                        visible,
                        range: i..last + 1,
                        layer_start: range.start,
                    });
                }
            }
            i = last + 1;
            continue;
        }
        if layer_type == Some("2") {
            if let Some((REGION, values)) = line.split_once('=') {
                let mut values = values.split_whitespace();
                let parsed = (|| -> Option<(usize, Bounds)> {
                    let phase = values.next()?.parse().ok()?;
                    let mut coord = || values.next()?.parse().ok();
                    let bounds = Bounds {
                        x: coord()?,
                        y: coord()?,
                        width: coord()?,
                        height: coord()?,
                    };
                    (phase < 4 && values.next().is_none() && bounds.validate().is_ok())
                        .then_some((phase, bounds))
                })();
                if let Some((phase, bounds)) = parsed {
                    output.push(Annotation {
                        bounds,
                        kind: AnnotationKind::ClockRegion { phase },
                        visible,
                        range: i..i + 1,
                        layer_start: range.start,
                    });
                }
            }
        }
        i += 1;
    }
}

fn parse_bounds(lines: &[String]) -> Result<Bounds> {
    let bounds = Bounds {
        x: number(lines, "bounding_box.xWorld")?,
        y: number(lines, "bounding_box.yWorld")?,
        width: number(lines, "bounding_box.cxWorld")?,
        height: number(lines, "bounding_box.cyWorld")?,
    };
    bounds.validate()?;
    Ok(bounds)
}

fn validate_kind(kind: &AnnotationKind) -> Result<()> {
    match kind {
        AnnotationKind::ClockRegion { phase } if *phase > 3 => {
            Err("clock phase must be 0–3".into())
        }
        AnnotationKind::Label { text, .. }
            if text.trim().is_empty() || text.chars().any(char::is_control) =>
        {
            Err("drawing label must contain single-line text".into())
        }
        _ => Ok(()),
    }
}

fn region_line(bounds: Bounds, phase: usize) -> String {
    format!(
        "{REGION}={phase} {} {} {} {}",
        bounds.x, bounds.y, bounds.width, bounds.height
    )
}

impl Design {
    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }
    fn check_substrate_overlap(
        &self,
        bounds: Bounds,
        layer_start: usize,
        editing: Option<usize>,
    ) -> Result<()> {
        for (i, other) in self.annotations.iter().enumerate() {
            let a = other.bounds;
            if editing != Some(i + 1)
                && other.layer_start == layer_start
                && matches!(other.kind, AnnotationKind::Substrate { .. })
                && bounds.x < a.x + a.width
                && a.x < bounds.x + bounds.width
                && bounds.y < a.y + a.height
                && a.y < bounds.y + bounds.height
            {
                return Err(format!(
                    "substrate overlaps object {} on the same layer",
                    i + 1
                ));
            }
        }
        Ok(())
    }
    pub fn add_annotation(&mut self, bounds: Bounds, kind: AnnotationKind) -> Result<usize> {
        if matches!(kind, AnnotationKind::Ruler { .. }) {
            ruler::validate(bounds)?;
        } else {
            bounds.validate()?;
        }
        validate_kind(&kind)?;
        let is_substrate = matches!(kind, AnnotationKind::Substrate { .. });
        let Bounds {
            x,
            y,
            width,
            height,
        } = bounds;
        let (layer_type,name,object)=match kind{
            AnnotationKind::ClockRegion{phase}=>("2","Clocking",region_line(bounds,phase)),
            AnnotationKind::Ruler{rgb}=>("3","Drawing",ruler::serialize(bounds,rgb)),
            AnnotationKind::Substrate{spacing}=>{
                substrate::validate_spacing(spacing)?;
                ("0","Substrate",substrate::serialize(bounds,spacing))
            },
            AnnotationKind::Label{text,rgb:[r,g,b]}=>("3","Drawing",format!(
                "[TYPE:QCADLabel]\n[TYPE:QCADDesignObject]\nx={x}\ny={y}\nbSelected=FALSE\nclr.red={r}\nclr.green={g}\nclr.blue={b}\nbounding_box.xWorld={x}\nbounding_box.yWorld={y}\nbounding_box.cxWorld={width}\nbounding_box.cyWorld={height}\n[#TYPE:QCADDesignObject]\npsz={text}\n[#TYPE:QCADLabel]")),
        };
        let (index,block)=match self.lines.iter().enumerate().find(|(i,l)|{
            l.trim()=="[TYPE:QCADLayer]" && end(&self.lines,*i,"QCADLayer")
                .is_ok_and(|stop|field(&self.lines[i+1..stop],"type")==Some(layer_type)
                    && field(&self.lines[i+1..stop],"status")!=Some("2"))
        }) {
            Some((start,_))=>{
                if is_substrate {self.check_substrate_overlap(bounds,start,None)?;}
                (end(&self.lines,start,"QCADLayer")?,object)
            },
            None=>(self.lines.iter().position(|l|l.trim()=="[#TYPE:DESIGN]").ok_or("missing design end")?,
                format!("[TYPE:QCADLayer]\ntype={layer_type}\nstatus=0\npszDescription={name}\n{object}\n[#TYPE:QCADLayer]")),
        };
        let id = self
            .annotations
            .partition_point(|entry| entry.range.start < index)
            + 1;
        let mut candidate = self.clone();
        candidate.splice_lines(index..index, block.lines().map(str::to_owned).collect());
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(id)
    }
    pub fn annotation(&self, id: usize) -> Result<&Annotation> {
        id.checked_sub(1)
            .and_then(|i| self.annotations.get(i))
            .ok_or_else(|| format!("unknown annotation {id}"))
    }
    pub fn edit_annotation(
        &mut self,
        id: usize,
        bounds: Bounds,
        kind: AnnotationKind,
    ) -> Result<()> {
        if matches!(kind, AnnotationKind::Ruler { .. }) {
            ruler::validate(bounds)?;
        } else {
            bounds.validate()?;
        }
        validate_kind(&kind)?;
        let old = self.annotation(id)?;
        let mut candidate = self.clone();
        let Bounds {
            x,
            y,
            width,
            height,
        } = bounds;
        match (&old.kind, kind) {
            (AnnotationKind::Ruler { rgb: original }, AnnotationKind::Ruler { rgb }) => {
                if *original != rgb {
                    return Err("ruler color comes from the native record".into());
                }
                ruler::update(&mut candidate.lines[old.range.clone()], old.bounds, bounds)?;
            }

            (
                AnnotationKind::Substrate { spacing: previous },
                AnnotationKind::Substrate { spacing },
            ) => {
                if spacing != *previous {
                    substrate::validate_spacing(spacing)?;
                }
                if bounds != old.bounds {
                    self.check_substrate_overlap(bounds, old.layer_start, Some(id))?;
                }
                substrate::update(
                    &mut candidate.lines[old.range.clone()],
                    old.bounds,
                    bounds,
                    spacing,
                )?;
            }

            (AnnotationKind::ClockRegion { .. }, AnnotationKind::ClockRegion { phase }) => {
                candidate.lines[old.range.start] = region_line(bounds, phase)
            }
            (
                AnnotationKind::Label { .. },
                AnnotationKind::Label {
                    text,
                    rgb: [r, g, b],
                },
            ) => {
                let mut insert = Vec::new();
                let mut geometry = Vec::new();
                for (key, value) in [
                    ("x", x.to_string()),
                    ("y", y.to_string()),
                    ("bounding_box.xWorld", x.to_string()),
                    ("bounding_box.yWorld", y.to_string()),
                    ("bounding_box.cxWorld", width.to_string()),
                    ("bounding_box.cyWorld", height.to_string()),
                    ("clr.red", r.to_string()),
                    ("clr.green", g.to_string()),
                    ("clr.blue", b.to_string()),
                    ("psz", text),
                ] {
                    let target = old.range.clone().find(|&i| {
                        self.lines[i]
                            .trim()
                            .split_once('=')
                            .is_some_and(|(k, _)| k == key)
                    });
                    if let Some(i) = target {
                        candidate.lines[i] = format!("{key}={value}");
                    } else if key == "psz" {
                        insert.push(format!("{key}={value}"));
                    } else {
                        geometry.push(format!("{key}={value}"));
                    }
                }
                let at = old.range.end - 1;
                candidate.splice_lines(at..at, insert);
                if !geometry.is_empty() {
                    let at = old
                        .range
                        .clone()
                        .find(|&i| self.lines[i].trim() == "[#TYPE:QCADDesignObject]")
                        .ok_or("label geometry end missing")?;
                    candidate.splice_lines(at..at, geometry);
                }
            }
            _ => return Err("annotation type cannot be changed".into()),
        }
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }
    pub fn remove_annotation(&mut self, id: usize) -> Result<()> {
        let range = self.annotation(id)?.range.clone();
        let mut candidate = self.clone();
        candidate.splice_lines(range, Vec::new());
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }
    pub fn apply_clock_region(&mut self, id: usize, layer: Option<usize>) -> Result<usize> {
        let annotation = self.annotation(id)?;
        let AnnotationKind::ClockRegion { phase } = annotation.kind else {
            return Err("selected object is not a clock region".into());
        };
        if layer.is_some_and(|i| i >= self.layers.len()) {
            return Err("unknown cell layer".into());
        }
        let mut candidate = self.clone();
        let mut affected = 0;
        for cell in &self.cells {
            if layer.is_none_or(|layer| layer == cell.layer)
                && annotation.bounds.contains(cell.x, cell.y)
            {
                let (i, _) = cell_fields(&self.lines, cell.range.clone())
                    .into_iter()
                    .find(|(i, s)| {
                        *s == CellScope::Properties
                            && self.lines[*i].trim().starts_with("cell_options.clock=")
                    })
                    .ok_or("cell clock field missing")?;
                candidate.lines[i] = format!("cell_options.clock={phase}");
                affected += 1;
            }
        }
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(affected)
    }
}
