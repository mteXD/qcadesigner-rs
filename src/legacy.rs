//! QCADesigner 2.x text format. Original lines are retained, including unknown objects.
use crate::Result;
mod annotations;
mod ruler;
mod substrate;
pub use annotations::{Annotation, AnnotationKind, Bounds};
use std::{fs, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Normal,
    Input,
    Output,
    Fixed,
}
#[derive(Debug, Clone, Copy)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub diameter: f64,
    pub charge: f64,
}
#[derive(Debug, Clone)]
pub struct Cell {
    pub id: usize,
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub clock: usize,
    pub function: Function,
    pub label: String,
    pub dots: [Dot; 4],
    pub mode: String,
    pub ignore_energy: bool,
    range: std::ops::Range<usize>,
}
#[derive(Debug, Clone)]
pub struct Layer {
    pub name: String,
    pub status: u32,
}
/// A layer record in file order, including layers that do not contain cells.
#[derive(Debug, Clone)]
pub struct DocumentLayer {
    pub name: String,
    pub visible: bool,
    start: usize,
}
#[derive(Debug, Clone)]
pub struct Design {
    pub cells: Vec<Cell>,
    pub layers: Vec<Layer>,
    lines: Vec<String>,
    pub has_buses: bool,
    newline: String,
    endings: Vec<String>,
    next_id: usize,
    layer_ranges: Vec<std::ops::Range<usize>>,
    document_layers: Vec<DocumentLayer>,
    annotations: Vec<Annotation>,
}

fn field<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    lines.iter().find_map(|l| {
        let (k, v) = l.trim().split_once('=')?;
        (k == key).then_some(v)
    })
}
fn number(lines: &[String], key: &str) -> Result<f64> {
    let s = field(lines, key).ok_or_else(|| format!("missing {key}"))?;
    let n = s
        .parse::<f64>()
        .map_err(|_| format!("invalid {key}: {s}"))?;
    if n.is_finite() {
        Ok(n)
    } else {
        Err(format!("non-finite {key}"))
    }
}
fn end(lines: &[String], start: usize, tag: &str) -> Result<usize> {
    let closing = format!("[#TYPE:{tag}]");
    (start + 1..lines.len())
        .find(|&i| lines[i].trim() == closing.as_str())
        .ok_or_else(|| format!("unclosed {tag} at line {}", start + 1))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellScope {
    Properties,
    Geometry,
    Dot,
    Label,
}

// Only known, direct child records are writable. Future nested objects are opaque,
// even when they use familiar field names such as x, charge or psz.
fn cell_fields(lines: &[String], range: std::ops::Range<usize>) -> Vec<(usize, CellScope)> {
    let mut stack = Vec::new();
    let mut result = Vec::new();
    for i in range {
        let line = lines[i].trim();
        if let Some(tag) = line
            .strip_prefix("[TYPE:")
            .and_then(|s| s.strip_suffix(']'))
        {
            stack.push(tag);
        } else if line.starts_with("[#TYPE:") {
            stack.pop();
        } else {
            let scope = match stack.as_slice() {
                ["QCADCell"] => Some(CellScope::Properties),
                ["QCADCell", "QCADDesignObject"]
                | ["QCADCell", "QCADLabel", "QCADDesignObject"] => Some(CellScope::Geometry),
                ["QCADCell", "CELL_DOT"] => Some(CellScope::Dot),
                ["QCADCell", "QCADLabel"] => Some(CellScope::Label),
                _ => None,
            };
            if let Some(scope) = scope {
                result.push((i, scope));
            }
        }
    }
    result
}
fn parse_cell(
    lines: &[String],
    start: usize,
    stop: usize,
    layer: usize,
    id: usize,
) -> Result<Cell> {
    let body = &lines[start + 1..stop];
    let p = body
        .iter()
        .position(|l| l.trim() == "[TYPE:QCADDesignObject]")
        .ok_or("missing cell geometry")?;
    let q = end(body, p, "QCADDesignObject")?;
    let geo = &body[p + 1..q];
    let width = number(body, "cell_options.cxCell")?;
    let height = number(body, "cell_options.cyCell")?;
    if width <= 0.0 || height <= 0.0 {
        return Err("nonpositive cell size".into());
    }
    let clock = number(body, "cell_options.clock")?;
    if !(0.0..=3.0).contains(&clock) || clock.fract() != 0.0 {
        return Err("clock must be 0–3".into());
    }
    let function = match field(body, "cell_function").unwrap_or("") {
        "QCAD_CELL_NORMAL" => Function::Normal,
        "QCAD_CELL_INPUT" => Function::Input,
        "QCAD_CELL_OUTPUT" => Function::Output,
        "QCAD_CELL_FIXED" => Function::Fixed,
        other => return Err(format!("unknown cell function {other}")),
    };
    let mut dots = Vec::new();
    let mut label = field(body, "label").unwrap_or("").to_owned();
    let mut i = q + 1;
    while i < body.len() {
        match body[i].trim() {
            "[TYPE:CELL_DOT]" => {
                let e = end(body, i, "CELL_DOT")?;
                let d = &body[i + 1..e];
                let diameter = number(d, "diameter")?;
                if diameter <= 0.0 {
                    return Err("nonpositive dot diameter".into());
                }
                dots.push(Dot {
                    x: number(d, "x")?,
                    y: number(d, "y")?,
                    diameter,
                    charge: number(d, "charge")?,
                });
                i = e;
            }
            "[TYPE:QCADLabel]" => {
                let e = end(body, i, "QCADLabel")?;
                label = field(&body[i + 1..e], "psz").unwrap_or("").to_owned();
                i = e;
            }
            _ => {}
        }
        i += 1;
    }
    if number(body, "number_of_dots")? != 4.0 {
        return Err("only four-dot cells are supported".into());
    }
    Ok(Cell {
        id,
        layer,
        x: number(geo, "x")?,
        y: number(geo, "y")?,
        width,
        height,
        clock: clock as usize,
        function,
        label,
        dots: dots
            .try_into()
            .map_err(|_| "expected four serialized dots")?,
        ignore_energy: field(body, "cell_options.ignore_energy") == Some("TRUE"),
        mode: field(body, "cell_options.mode").unwrap_or("").to_owned(),
        range: start..stop + 1,
    })
}
impl Design {
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        Self::parse(&fs::read_to_string(path).map_err(|e| e.to_string())?)
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut lines = Vec::new();
        let mut endings = Vec::new();
        for line in text.split_inclusive('\n') {
            let (body, ending) = if let Some(body) = line.strip_suffix("\r\n") {
                (body, "\r\n")
            } else if let Some(body) = line.strip_suffix('\n') {
                (body, "\n")
            } else {
                (line, "")
            };
            lines.push(body.to_owned());
            endings.push(ending.to_owned());
        }
        let version = number(&lines, "qcadesigner_version")?;
        if (0.0..2.0).contains(&version) && version > 0.0 {
            return import_v1(&lines);
        }
        if !(2.0..3.0).contains(&version) {
            return Err(format!(
                "unsupported QCA version {version}; expected a positive version below 3"
            ));
        }
        let begin = lines
            .iter()
            .position(|l| l.trim() == "[TYPE:DESIGN]")
            .ok_or("missing design")?;
        let stop = end(&lines, begin, "DESIGN")?;
        let mut cells = Vec::new();
        let mut layers = Vec::new();
        let mut layer_ranges = Vec::new();
        let mut document_layers = Vec::new();
        let mut annotations = Vec::new();
        let mut i = begin + 1;
        while i < stop {
            if lines[i].trim() == "[TYPE:QCADLayer]" {
                let e = end(&lines, i, "QCADLayer")?;
                if e >= stop {
                    return Err("layer extends beyond design".into());
                }
                let block = &lines[i + 1..e];
                let cell_layer = field(block, "type") == Some("1");
                let mut document_layer = DocumentLayer {
                    name: field(block, "pszDescription")
                        .unwrap_or(if cell_layer { "Cell layer" } else { "Layer" })
                        .to_owned(),
                    visible: field(block, "status") != Some("2"),
                    start: i,
                };
                annotations::parse_layer(&lines, i..e + 1, &mut annotations);
                if cell_layer {
                    let layer = layers.len();
                    layer_ranges.push(i..e + 1);
                    layers.push(Layer {
                        name: document_layer.name.clone(),
                        status: field(block, "status")
                            .unwrap_or("0")
                            .parse()
                            .map_err(|_| "invalid layer status")?,
                    });
                    document_layer.visible = layers[layer].status != 2;
                    let mut j = i + 1;
                    while j < e {
                        if lines[j].trim() == "[TYPE:QCADCell]" {
                            let k = end(&lines, j, "QCADCell")?;
                            if k >= e {
                                return Err("cell extends beyond layer".into());
                            }
                            cells.push(
                                parse_cell(&lines, j, k, layer, cells.len() + 1)
                                    .map_err(|err| format!("cell at line {}: {err}", j + 1))?,
                            );
                            j = k;
                        }
                        j += 1;
                    }
                }
                document_layers.push(document_layer);
                i = e;
            }
            i += 1;
        }
        let has_buses = lines.iter().any(|l| l.trim() == "[TYPE:BUS]");
        Ok(Self {
            next_id: cells.len() + 1,
            cells,
            layers,
            lines,
            has_buses,
            newline: if text.contains("\r\n") { "\r\n" } else { "\n" }.into(),
            endings,
            layer_ranges,
            document_layers,
            annotations,
        })
    }
    pub fn document_layers(&self) -> &[DocumentLayer] {
        &self.document_layers
    }
    pub(crate) fn cell_document_layer(&self, cell: &Cell) -> usize {
        self.document_layer_index(self.layer_ranges[cell.layer].start)
    }
    pub(crate) fn annotation_document_layer(&self, annotation: &Annotation) -> usize {
        self.document_layer_index(annotation.layer_start)
    }
    fn document_layer_index(&self, start: usize) -> usize {
        self.document_layers
            .binary_search_by_key(&start, |layer| layer.start)
            .expect("parsed object belongs to a document layer")
    }
    pub fn cell(&self, id: usize) -> Result<&Cell> {
        self.cells
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("unknown cell c{id:04}"))
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        for (line, ending) in self.lines.iter().zip(&self.endings) {
            s.push_str(line);
            s.push_str(ending);
        }
        s
    }
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        fs::write(path, self.text()).map_err(|e| e.to_string())
    }
    /// Moves cell, dot and label geometry together; retains all other serialized fields.
    pub fn move_cell(&mut self, id: usize, dx: f64, dy: f64) -> Result<()> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err("non-finite displacement".into());
        }
        if dx == 0.0 && dy == 0.0 {
            self.cell(id)?;
            return Ok(());
        }
        let range = self.cell(id)?.range.clone();
        let mut replacements = Vec::new();
        for (i, scope) in cell_fields(&self.lines, range) {
            if !matches!(scope, CellScope::Geometry | CellScope::Dot) {
                continue;
            }
            let Some((key, value)) = self.lines[i].trim().split_once('=') else {
                continue;
            };
            let delta = match key {
                "x" | "xTop" | "xBot" | "bounding_box.xWorld" => dx,
                "y" | "yTop" | "yBot" | "bounding_box.yWorld" => dy,
                _ => continue,
            };
            let n = value
                .parse::<f64>()
                .map_err(|_| format!("invalid coordinate at line {}", i + 1))?
                + delta;
            if !n.is_finite() {
                return Err("coordinate overflow".into());
            }
            if delta != 0.0 {
                // Keep the existing movement serialization for CLI compatibility,
                // but do not round tiny coordinates to zero or lose f64 precision.
                let fixed = format!("{n:.15}");
                let value = if fixed.parse::<f64>() == Ok(n) {
                    fixed
                } else {
                    n.to_string()
                };
                replacements.push((i, format!("{key}={value}")));
            }
        }
        let mut lines = self.lines.clone();
        for (i, value) in replacements {
            lines[i] = value;
        }
        let candidate = parse_cell(
            &lines,
            self.cell(id)?.range.start,
            self.cell(id)?.range.end - 1,
            self.cell(id)?.layer,
            id,
        )?;
        self.lines = lines;
        let index = self.cell_index(id)?;
        self.cells[index] = candidate;
        Ok(())
    }
    pub fn io(&self, function: Function) -> Vec<usize> {
        self.cells
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (c.function == function).then_some(i))
            .collect()
    }
}
impl Cell {
    pub fn identifier(&self) -> String {
        format!("c{:04}", self.id)
    }
}

/// Partial property update. Labels are single-line legacy text, not markup.
#[derive(Debug, Clone, Default)]
pub struct CellEdit {
    pub clock: Option<usize>,
    pub function: Option<Function>,
    pub polarization: Option<f64>,
    pub label: Option<String>,
}

/// New standard four-dot cell; geometry is in legacy world units (nm).
#[derive(Debug, Clone)]
pub struct NewCell {
    pub layer: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dot_diameter: f64,
    pub properties: CellEdit,
}
impl NewCell {
    pub fn at(layer: usize, x: f64, y: f64) -> Self {
        Self {
            layer,
            x,
            y,
            width: 18.,
            height: 18.,
            dot_diameter: 5.,
            properties: CellEdit::default(),
        }
    }
}

impl Design {
    /// A valid empty legacy document with one editable cell layer.
    pub fn empty() -> Self {
        Self::parse("[VERSION]\nqcadesigner_version=2.000000\n[#VERSION]\n[TYPE:DESIGN]\n[TYPE:QCADLayer]\ntype=1\nstatus=0\npszDescription=Main Cell Layer\n[#TYPE:QCADLayer]\n[#TYPE:DESIGN]\n").expect("built-in empty document")
    }

    /// Explicit session-ID to simulation/serialized-vector index mapping.
    pub fn cell_index(&self, id: usize) -> Result<usize> {
        self.cells
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| format!("unknown cell c{id:04}"))
    }

    pub(crate) fn reserve_ids_from(&mut self, next: usize) {
        self.next_id = self.next_id.max(next);
    }
    pub(crate) fn next_id(&self) -> usize {
        self.next_id
    }

    // Reparse after a structural splice, assigning IDs explicitly in serialized order.
    fn rebuild(&mut self, ids: &[usize]) -> Result<()> {
        let mut candidate = Self::parse(&self.text())?;
        if candidate.cells.len() != ids.len() {
            return Err("cell mapping mismatch".into());
        }
        for (cell, id) in candidate.cells.iter_mut().zip(ids) {
            cell.id = *id;
        }
        candidate.next_id = self.next_id;
        *self = candidate;
        Ok(())
    }

    /// Rejects interior overlap of affected cells on the same cell layer. Touching edges are legal.
    pub fn validate_placement(&self, ids: &[usize]) -> Result<()> {
        for id in ids {
            let a = self.cell(*id)?;
            for b in &self.cells {
                if a.id != b.id
                    && a.layer == b.layer
                    && (a.x - b.x).abs() < (a.width + b.width) / 2.
                    && (a.y - b.y).abs() < (a.height + b.height) / 2.
                {
                    return Err(format!(
                        "cells {} and {} overlap",
                        a.identifier(),
                        b.identifier()
                    ));
                }
            }
        }
        Ok(())
    }

    /// Atomic group translation, unlike the permissive research displacement API `move_cell`.
    pub fn translate_cells(&mut self, ids: &[usize], dx: f64, dy: f64) -> Result<()> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err("non-finite displacement".into());
        }
        let mut candidate = self.clone();
        let unique: std::collections::BTreeSet<_> = ids.iter().copied().collect();
        for id in unique {
            candidate.move_cell(id, dx, dy)?;
        }
        candidate.validate_placement(ids)?;
        *self = candidate;
        Ok(())
    }

    pub fn delete_cells(&mut self, ids: &[usize]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let buses = self.buses()?;
        let mut ranges = Vec::new();
        for id in ids {
            ranges.push(self.cell(*id)?.range.clone());
        }
        ranges.sort_by_key(|r| r.start);
        ranges.dedup();
        let remaining: Vec<_> = self
            .cells
            .iter()
            .filter(|c| !ids.contains(&c.id))
            .map(|c| c.id)
            .collect();
        let mut candidate = self.clone();
        for range in ranges.into_iter().rev() {
            candidate.lines.drain(range.clone());
            candidate.endings.drain(range);
        }
        candidate.rebuild(&remaining)?;
        candidate.restore_members(&buses)?;
        *self = candidate;
        Ok(())
    }

    /// Insert a standard cell without normalizing unrelated legacy records.
    pub fn add_cell(&mut self, new: NewCell) -> Result<usize> {
        let buses = self.buses()?;
        let range = self
            .layer_ranges
            .get(new.layer)
            .ok_or("unknown cell layer")?;
        if ![new.x, new.y, new.width, new.height, new.dot_diameter]
            .iter()
            .all(|n| n.is_finite())
            || new.width <= 0.
            || new.height <= 0.
            || new.dot_diameter <= 0.
            || new.dot_diameter > new.width.min(new.height) / 2.
            || ![(new.x, new.width), (new.y, new.height)]
                .iter()
                .all(|(center, size)| {
                    let lo = center - size / 2.;
                    let hi = center + size / 2.;
                    lo.is_finite() && hi.is_finite() && lo < *center && hi > *center
                })
        {
            return Err("invalid new cell geometry".into());
        }
        let mut block = format!("[TYPE:QCADCell]\n[TYPE:QCADDesignObject]\nx={}\ny={}\nbSelected=FALSE\nclr.red=0\nclr.green=65535\nclr.blue=0\nbounding_box.xWorld={}\nbounding_box.yWorld={}\nbounding_box.cxWorld={}\nbounding_box.cyWorld={}\n[#TYPE:QCADDesignObject]\ncell_options.cxCell={}\ncell_options.cyCell={}\ncell_options.dot_diameter={}\ncell_options.clock=0\ncell_options.mode=QCAD_CELL_MODE_NORMAL\ncell_options.ignore_energy=FALSE\ncell_function=QCAD_CELL_NORMAL\nnumber_of_dots=4\n", new.x, new.y, new.x-new.width/2., new.y-new.height/2., new.width, new.height, new.width, new.height, new.dot_diameter);
        for (sx, sy) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            block.push_str(&format!("[TYPE:CELL_DOT]\nx={}\ny={}\ndiameter={}\ncharge=8.01088231e-20\nspin=0\npotential=0\n[#TYPE:CELL_DOT]\n", new.x+sx*new.width/4., new.y+sy*new.height/4., new.dot_diameter));
        }
        block.push_str("[#TYPE:QCADCell]\n");
        let mut candidate = self.clone();
        let id = candidate.next_id;
        candidate.next_id = id.checked_add(1).ok_or("cell ID exhausted")?;
        let insert = range.end - 1;
        let mut ids: Vec<_> = self.cells.iter().map(|c| c.id).collect();
        let index = self
            .cells
            .iter()
            .take_while(|c| c.range.start < insert)
            .count();
        ids.insert(index, id);
        let lines: Vec<_> = block.lines().map(str::to_owned).collect();
        let endings = vec![self.newline.clone(); lines.len()];
        candidate.lines.splice(insert..insert, lines);
        candidate.endings.splice(insert..insert, endings);
        candidate.rebuild(&ids)?;
        candidate.restore_members(&buses)?;
        candidate.edit_cell(id, new.properties)?;
        candidate.validate_placement(&[id])?;
        *self = candidate;
        Ok(id)
    }

    pub fn set_ignore_energy(&mut self, id: usize, ignored: bool) -> Result<()> {
        let cell = self.cell(id)?;
        if cell.ignore_energy == ignored {
            return Ok(());
        }
        let range = cell.range.clone();
        let mut candidate = self.clone();
        let field = format!(
            "cell_options.ignore_energy={}",
            if ignored { "TRUE" } else { "FALSE" }
        );
        if let Some((i, _)) =
            cell_fields(&self.lines, range.clone())
                .into_iter()
                .find(|&(i, scope)| {
                    scope == CellScope::Properties
                        && self.lines[i]
                            .trim()
                            .starts_with("cell_options.ignore_energy=")
                })
        {
            candidate.lines[i] = field;
        } else {
            candidate.splice_lines(range.end - 1..range.end - 1, vec![field]);
        }
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }

    pub fn edit_cell(&mut self, id: usize, edit: CellEdit) -> Result<()> {
        self.edit_cell_impl(id, edit, true)
    }

    /// Keep the label independent of polarization in the cell property editor.
    pub(crate) fn edit_cell_properties(&mut self, id: usize, edit: CellEdit) -> Result<()> {
        self.edit_cell_impl(id, edit, false)
    }

    fn edit_cell_impl(
        &mut self,
        id: usize,
        edit: CellEdit,
        polarization_label: bool,
    ) -> Result<()> {
        let cell = self.cell(id)?;
        if edit.clock.is_some_and(|c| c > 3) {
            return Err("clock must be 0–3".into());
        }
        let buses = if edit.function.is_some_and(|f| f != cell.function) {
            self.buses()?
        } else {
            Vec::new()
        };
        let function = edit.function.unwrap_or(cell.function);
        if let Some(p) = edit.polarization {
            if !p.is_finite() || !(-1.0..=1.0).contains(&p) || function != Function::Fixed {
                return Err(
                    "polarization requires a fixed cell and a finite value in [-1,1]".into(),
                );
            }
        }
        if edit
            .label
            .as_ref()
            .is_some_and(|s| s.contains(['\n', '\r', '\0']))
        {
            return Err("label must be single-line text".into());
        }
        let mut candidate = self.clone();
        let range = cell.range.clone();
        let role = match function {
            Function::Normal => "QCAD_CELL_NORMAL",
            Function::Input => "QCAD_CELL_INPUT",
            Function::Output => "QCAD_CELL_OUTPUT",
            Function::Fixed => "QCAD_CELL_FIXED",
        };
        let mut dot = 0;
        for (i, scope) in cell_fields(&self.lines, range.clone()) {
            let Some((key, _)) = self.lines[i].trim().split_once('=') else {
                continue;
            };
            let value = match key {
                "cell_options.clock" if scope == CellScope::Properties => {
                    edit.clock.map(|v| v.to_string())
                }
                "cell_function" if scope == CellScope::Properties && edit.function.is_some() => {
                    Some(role.to_owned())
                }
                "charge" if scope == CellScope::Dot => {
                    let v = edit.polarization.map(|p| {
                        // Match qcad_cell_set_polarization, including operation order.
                        let half = 0.801088231e-19;
                        let polarized = half * p;
                        (if dot % 2 == 0 {
                            polarized + half
                        } else {
                            half - polarized
                        })
                        .to_string()
                    });
                    dot += 1;
                    v
                }
                _ => None,
            };
            if let Some(value) = value {
                candidate.lines[i] = format!("{key}={value}");
            }
        }
        let label = if polarization_label {
            edit.label
                .or_else(|| edit.polarization.map(|p| format!("{p:.2}")))
        } else {
            edit.label
        };
        if let Some(label) = label {
            let label_start =
                (range.start..range.end).find(|&i| self.lines[i].trim() == "[TYPE:QCADLabel]");
            if let Some(start) = label_start {
                let stop = end(&self.lines, start, "QCADLabel")?;
                if let Some((i, _)) =
                    cell_fields(&self.lines, range.clone())
                        .into_iter()
                        .find(|(i, scope)| {
                            *scope == CellScope::Label && self.lines[*i].trim().starts_with("psz=")
                        })
                {
                    candidate.lines[i] = format!("psz={label}");
                } else {
                    candidate.lines.insert(stop, format!("psz={label}"));
                    candidate.endings.insert(stop, self.newline.clone());
                }
            } else {
                let block = format!("[TYPE:QCADLabel]\n[TYPE:QCADDesignObject]\nx={}\ny={}\nbSelected=FALSE\nclr.red=0\nclr.green=65535\nclr.blue=0\nbounding_box.xWorld={}\nbounding_box.yWorld={}\nbounding_box.cxWorld=18\nbounding_box.cyWorld=10\n[#TYPE:QCADDesignObject]\npsz={label}\n[#TYPE:QCADLabel]", cell.x, cell.y-cell.height/2.-10., cell.x-9., cell.y-cell.height/2.-15.);
                let lines: Vec<_> = block.lines().map(str::to_owned).collect();
                let endings = vec![self.newline.clone(); lines.len()];
                let insert = range.end - 1;
                candidate.lines.splice(insert..insert, lines);
                candidate.endings.splice(insert..insert, endings);
            }
        }
        let ids: Vec<_> = self.cells.iter().map(|c| c.id).collect();
        candidate.rebuild(&ids)?;
        candidate.restore_members(&buses)?;
        *self = candidate;
        Ok(())
    }

    /// Substrate grid origins are bounding-box origins, not object centers.
    pub fn substrate_grids(&self) -> Result<Vec<(f64, f64, f64)>> {
        let mut grids = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            if line.trim() == "[TYPE:QCADSubstrate]" {
                let e = end(&self.lines, i, "QCADSubstrate")?;
                let record = &self.lines[i..=e];
                if let (Some(bounds), Some(spacing)) = (
                    substrate::parse_geometry(record),
                    substrate::grid_spacing(record),
                ) {
                    grids.push((bounds.x, bounds.y, spacing));
                    continue;
                }
                let body = &self.lines[i + 1..e];
                grids.push((
                    number(body, "bounding_box.xWorld")?,
                    number(body, "bounding_box.yWorld")?,
                    number(body, "grid_spacing")?,
                ));
            }
        }
        Ok(grids)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bus {
    pub name: String,
    pub function: Function,
    /// Session cell IDs in the order serialized by BUS_DATA.
    pub members: Vec<usize>,
}
/// Decode role-relative indices in design and simulation-output bus layouts.
pub(crate) fn decode_buses(lines: &[String]) -> Result<Vec<Bus>> {
    let mut result = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.trim() != "[TYPE:BUS]" {
            continue;
        }
        let body = &lines[i + 1..end(lines, i, "BUS")?];
        let name = field(body, "pszName").unwrap_or("").to_owned();
        let function = match field(body, "bus_function") {
            Some("1") => Function::Input,
            Some("2") => Function::Output,
            _ => return Err(format!("invalid bus function at line {}", i + 1)),
        };
        let start = body
            .iter()
            .position(|l| l.trim() == "[BUS_DATA]")
            .ok_or("missing BUS_DATA")?
            + 1;
        let stop = body[start..]
            .iter()
            .position(|l| l.trim() == "[#BUS_DATA]")
            .ok_or("unclosed BUS_DATA")?
            + start;
        let mut members = Vec::new();
        for word in body[start..stop].iter().flat_map(|l| l.split_whitespace()) {
            let index: usize = word
                .parse()
                .map_err(|_| format!("invalid bus index {word}"))?;
            members.push(index);
        }
        if members.is_empty() {
            return Err(format!("empty bus {name}"));
        }
        result.push(Bus {
            name,
            function,
            members,
        });
    }
    Ok(result)
}
impl Design {
    pub fn buses(&self) -> Result<Vec<Bus>> {
        let mut buses = decode_buses(&self.lines)?;
        let mut used = std::collections::HashSet::new();
        for bus in &mut buses {
            let master = self.io(bus.function);
            for member in &mut bus.members {
                *member = self.cells[*master
                    .get(*member)
                    .ok_or_else(|| format!("out-of-range index {member} in bus {}", bus.name))?]
                .id;
                if !used.insert(*member) {
                    return Err(format!("duplicate bus member c{member:04}"));
                }
            }
        }
        Ok(buses)
    }
    pub fn exhaustive_order(&self, role: Function) -> Result<Vec<usize>> {
        let master = self.io(role);
        if !self.has_buses {
            return Ok(master);
        }
        let indices: std::collections::HashMap<_, _> =
            master.iter().map(|&i| (self.cells[i].id, i)).collect();
        let mut order = Vec::new();
        let mut used = std::collections::HashSet::new();
        for bus in self.buses()?.into_iter().filter(|b| b.function == role) {
            for id in bus.members {
                order.push(indices[&id]);
                used.insert(id);
            }
        }
        order.extend(
            master
                .into_iter()
                .filter(|&i| !used.contains(&self.cells[i].id)),
        );
        Ok(order)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorTable {
    pub active: Vec<bool>,
    pub rows: Vec<Vec<bool>>,
}
impl VectorTable {
    pub fn parse(text: &str, width: usize) -> Result<Self> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.split('#').next().unwrap_or("").trim()))
            .filter(|(_, l)| !l.is_empty());
        if lines.next().map(|(_, l)| l) != Some("%%VECTOR TABLE%%") {
            return Err("missing %%VECTOR TABLE%% header".into());
        }
        let mut data = Vec::new();
        for (i, l) in lines {
            let bits: Vec<bool> = l
                .chars()
                .filter(|c| !c.is_ascii_whitespace())
                .map(|c| match c {
                    '0' => Ok(false),
                    '1' => Ok(true),
                    _ => Err(format!("invalid bit on vector line {i}")),
                })
                .collect::<Result<_>>()?;
            if bits.len() != width {
                return Err(format!(
                    "vector line {i}: expected {width} inputs, got {}",
                    bits.len()
                ));
            }
            data.push(bits);
        }
        if data.len() < 2 {
            return Err("vector table needs an active mask and at least one row".into());
        }
        Ok(Self {
            active: data.remove(0),
            rows: data,
        })
    }
    /// Use a simulation-only copy: upstream temporarily treats inactive inputs as normal cells.
    pub fn prepare(
        &self,
        design: &Design,
        cycles_per_row: usize,
    ) -> Result<(Design, crate::sim::Inputs)> {
        let inputs = design.io(Function::Input);
        if self.active.len() != inputs.len()
            || self.rows.is_empty()
            || self.rows.iter().any(|r| r.len() != inputs.len())
            || cycles_per_row == 0
        {
            return Err("vector table dimensions or cycles do not match design".into());
        }
        let mut copy = design.clone();
        for (&i, &active) in inputs.iter().zip(&self.active) {
            if !active {
                copy.cells[i].function = Function::Normal;
            }
        }
        let rows = self
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .zip(&self.active)
                    .filter_map(|(&bit, &active)| active.then_some(bit))
                    .collect()
            })
            .collect();
        Ok((
            copy,
            crate::sim::Inputs::Vectors {
                rows,
                cycles_per_row,
            },
        ))
    }
}

/// Serialized cell blocks without document-local IDs. Labels, charges and opaque children travel with a copy.
#[derive(Debug, Clone)]
pub struct Clipboard {
    blocks: Vec<Vec<String>>,
}
impl Design {
    fn ids(&self) -> Vec<usize> {
        self.cells.iter().map(|c| c.id).collect()
    }
    fn splice_lines(&mut self, range: std::ops::Range<usize>, lines: Vec<String>) {
        self.endings
            .splice(range.clone(), vec![self.newline.clone(); lines.len()]);
        self.lines.splice(range, lines);
    }
    fn restore_members(&mut self, buses: &[Bus]) -> Result<()> {
        if buses.is_empty() {
            return Ok(());
        }
        let starts: Vec<_> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, s)| s.trim() == "[TYPE:BUS]")
            .map(|(i, _)| i)
            .collect();
        if starts.len() != buses.len() {
            return Err("bus layout changed during edit".into());
        }
        for (start, bus) in starts.into_iter().zip(buses).rev() {
            let end = end(&self.lines, start, "BUS")?;
            let master = self.io(bus.function);
            let positions: Vec<_> = bus
                .members
                .iter()
                .filter_map(|id| master.iter().position(|&i| self.cells[i].id == *id))
                .map(|i| i.to_string())
                .collect();
            if positions.is_empty() {
                self.splice_lines(start..end + 1, Vec::new());
            } else {
                let open = (start..end)
                    .find(|&i| self.lines[i].trim() == "[BUS_DATA]")
                    .ok_or("missing BUS_DATA")?;
                let close = (open + 1..end)
                    .find(|&i| self.lines[i].trim() == "[#BUS_DATA]")
                    .ok_or("unclosed BUS_DATA")?;
                let original = self.lines[open + 1..close]
                    .iter()
                    .flat_map(|s| s.split_whitespace());
                if !original.eq(positions.iter().map(String::as_str)) {
                    self.splice_lines(open + 1..close, vec![positions.join(" ")]);
                }
            }
        }
        self.rebuild(&self.ids())
    }
    pub fn define_bus(&mut self, name: &str, ids: &[usize]) -> Result<()> {
        if name.is_empty() || name.contains(['\r', '\n', '\0']) || ids.is_empty() {
            return Err("bus requires a single-line name and one or more cells".into());
        }
        let role = self.cell(ids[0])?.function;
        if !matches!(role, Function::Input | Function::Output) {
            return Err("bus members must be inputs or outputs".into());
        }
        let master = self.io(role);
        let existing = self.buses()?;
        if existing.iter().any(|b| b.name == name) {
            return Err(format!("bus already exists: {name}"));
        }
        let mut seen: std::collections::HashSet<_> = existing
            .iter()
            .flat_map(|b| b.members.iter().copied())
            .collect();
        let mut positions = Vec::new();
        for id in ids {
            if !seen.insert(*id) {
                return Err(format!("c{id:04} already belongs to a bus"));
            }
            positions.push(
                master
                    .iter()
                    .position(|&i| self.cells[i].id == *id)
                    .ok_or("mixed or unknown bus member")?
                    .to_string(),
            );
        }
        let mut candidate = self.clone();
        let mut block = format!(
            "[TYPE:BUS]\npszName={name}\nbus_function={}\n[BUS_DATA]\n{}\n[#BUS_DATA]\n[#TYPE:BUS]",
            if role == Function::Input { 1 } else { 2 },
            positions.join(" ")
        );
        let at = match self
            .lines
            .iter()
            .position(|l| l.trim() == "[#TYPE:BUS_LAYOUT]")
        {
            Some(i) => i,
            None => {
                block = format!("[TYPE:BUS_LAYOUT]\n{block}\n[#TYPE:BUS_LAYOUT]");
                self.lines
                    .iter()
                    .position(|l| l.trim() == "[#TYPE:DESIGN]")
                    .ok_or("missing design end")?
            }
        };
        candidate.splice_lines(at..at, block.lines().map(str::to_owned).collect());
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }
    pub fn remove_bus(&mut self, name: &str) -> Result<()> {
        let index = self
            .buses()?
            .iter()
            .position(|b| b.name == name)
            .ok_or_else(|| format!("unknown bus {name}"))?;
        let start = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, s)| s.trim() == "[TYPE:BUS]")
            .nth(index)
            .unwrap()
            .0;
        let stop = end(&self.lines, start, "BUS")?;
        let mut candidate = self.clone();
        candidate.splice_lines(start..stop + 1, Vec::new());
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }
    pub fn copy_cells(&self, ids: &[usize]) -> Result<Clipboard> {
        if ids.is_empty() {
            return Err("select cells to copy".into());
        }
        let blocks = ids
            .iter()
            .map(|id| Ok(self.lines[self.cell(*id)?.range.clone()].to_vec()))
            .collect::<Result<_>>()?;
        Ok(Clipboard { blocks })
    }
    pub fn paste(
        &mut self,
        clipboard: &Clipboard,
        layer: usize,
        dx: f64,
        dy: f64,
    ) -> Result<Vec<usize>> {
        let buses = self.buses()?;
        let at = self
            .layer_ranges
            .get(layer)
            .ok_or("unknown paste layer")?
            .end
            - 1;
        let mut candidate = self.clone();
        let mut ids = self.ids();
        let mut fresh = Vec::new();
        for _ in &clipboard.blocks {
            fresh.push(candidate.next_id);
            candidate.next_id = candidate
                .next_id
                .checked_add(1)
                .ok_or("cell ID exhausted")?;
        }
        let index = self.cells.partition_point(|c| c.range.start < at);
        ids.splice(index..index, fresh.iter().copied());
        candidate.splice_lines(at..at, clipboard.blocks.iter().flatten().cloned().collect());
        candidate.rebuild(&ids)?;
        candidate.restore_members(&buses)?;
        candidate.translate_cells(&fresh, dx, dy)?;
        *self = candidate;
        Ok(fresh)
    }
    pub fn rotate_dots(&mut self, ids: &[usize], degrees: f64) -> Result<()> {
        if !degrees.is_finite() {
            return Err("non-finite rotation".into());
        }
        let (sin, cos) = degrees.to_radians().sin_cos();
        let mut candidate = self.clone();
        for id in ids {
            let cell = self.cell(*id)?;
            let mut dot = 0;
            for (line, scope) in cell_fields(&self.lines, cell.range.clone()) {
                if scope != CellScope::Dot {
                    continue;
                }
                let Some((key, _)) = self.lines[line].trim().split_once('=') else {
                    continue;
                };
                if !matches!(key, "x" | "y") {
                    continue;
                }
                // Pair components by dot block, independent of key ordering.
                let data = cell.dots.get(dot).ok_or("invalid dot block")?;
                let (x, y) = (data.x - cell.x, data.y - cell.y);
                let value = if key == "x" {
                    cell.x + x * cos - y * sin
                } else {
                    cell.y + x * sin + y * cos
                };
                candidate.lines[line] = format!("{key}={value}");
                if self.lines[line + 1..cell.range.end]
                    .iter()
                    .take_while(|s| s.trim() != "[#TYPE:CELL_DOT]")
                    .all(|s| !matches!(s.trim().split_once('='), Some(("x" | "y", _))))
                {
                    dot += 1;
                }
            }
        }
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }
    pub fn add_layer(&mut self, name: &str) -> Result<usize> {
        if name.is_empty() || name.contains(['\n', '\r', '\0']) {
            return Err("invalid layer name".into());
        }
        let at = self
            .lines
            .iter()
            .position(|l| l.trim() == "[#TYPE:DESIGN]")
            .ok_or("missing design end")?;
        let block =
            format!("[TYPE:QCADLayer]\ntype=1\nstatus=0\npszDescription={name}\n[#TYPE:QCADLayer]");
        let mut candidate = self.clone();
        candidate.splice_lines(at..at, block.lines().map(str::to_owned).collect());
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(self.layers.len() - 1)
    }
    pub fn rename_layer(&mut self, layer: usize, name: &str) -> Result<()> {
        if name.trim().is_empty() || name.contains(['\r', '\n', '\0']) {
            return Err("invalid layer name".into());
        }
        let range = self
            .layer_ranges
            .get(layer)
            .ok_or("unknown cell layer")?
            .clone();
        let header_end = (range.start + 1..range.end - 1)
            .find(|&i| self.lines[i].trim().starts_with("[TYPE:"))
            .unwrap_or(range.end - 1);
        let line = (range.start + 1..header_end)
            .find(|&i| self.lines[i].trim().starts_with("pszDescription="));
        let mut candidate = self.clone();
        let field = format!("pszDescription={name}");
        if let Some(i) = line {
            candidate.lines[i] = field;
        } else {
            candidate.splice_lines(header_end..header_end, vec![field]);
        }
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }

    pub fn remove_empty_layer(&mut self, layer: usize) -> Result<()> {
        let range = self
            .layer_ranges
            .get(layer)
            .ok_or("unknown cell layer")?
            .clone();
        if self.layers.len() == 1 {
            return Err("keep at least one cell layer".into());
        }
        if self.cells.iter().any(|c| c.layer == layer)
            || self.lines[range.start + 1..range.end - 1]
                .iter()
                .any(|l| l.trim().starts_with("[TYPE:"))
        {
            return Err("only empty cell layers can be removed".into());
        }
        let mut candidate = self.clone();
        candidate.splice_lines(range, Vec::new());
        candidate.rebuild(&self.ids())?;
        *self = candidate;
        Ok(())
    }

    pub fn move_layer(&mut self, from: usize, to: usize) -> Result<()> {
        if from == to && from < self.layers.len() {
            return Ok(());
        }
        let source = self
            .layer_ranges
            .get(from)
            .ok_or("unknown source layer")?
            .clone();
        let dest = self
            .layer_ranges
            .get(to)
            .ok_or("unknown destination layer")?;
        let at = if from < to {
            dest.end - source.len()
        } else {
            dest.start
        };
        let buses = self.buses()?;
        let mut candidate = self.clone();
        let lines: Vec<_> = candidate.lines.drain(source.clone()).collect();
        let endings: Vec<_> = candidate.endings.drain(source).collect();
        candidate.lines.splice(at..at, lines);
        candidate.endings.splice(at..at, endings);
        let mut order: Vec<_> = (0..self.layers.len()).collect();
        order.remove(from);
        order.insert(to, from);
        let ids: Vec<_> = order
            .iter()
            .flat_map(|layer| {
                self.cells
                    .iter()
                    .filter(move |c| c.layer == *layer)
                    .map(|c| c.id)
            })
            .collect();
        candidate.rebuild(&ids)?;
        candidate.restore_members(&buses)?;
        *self = candidate;
        Ok(())
    }
}

/// Import the pre-2.0 QCELL/QDOT representation as an editable 2.x document.
fn import_v1(lines: &[String]) -> Result<Design> {
    let mut document = Design::empty().text();
    let options = lines.iter().position(|l| l.trim() == "[DESIGN_OPTIONS]");
    if let Some(start) = options {
        let stop = lines[start + 1..]
            .iter()
            .position(|l| l.trim() == "[#DESIGN_OPTIONS]")
            .ok_or("unclosed DESIGN_OPTIONS")?
            + start
            + 1;
        if field(&lines[start + 1..stop], "grid_spacing").is_some() {
            let grid = number(&lines[start + 1..stop], "grid_spacing")?;
            if grid <= 0. {
                return Err("invalid legacy grid spacing".into());
            }
            let substrate=format!("[TYPE:QCADLayer]\ntype=0\nstatus=1\npszDescription=Substrate\n[TYPE:QCADSubstrate]\n[TYPE:QCADStretchyObject]\n[TYPE:QCADDesignObject]\nx=3000\ny=1500\nbSelected=FALSE\nclr.red=65535\nclr.green=65535\nclr.blue=65535\nbounding_box.xWorld=0\nbounding_box.yWorld=0\nbounding_box.cxWorld=6000\nbounding_box.cyWorld=3000\n[#TYPE:QCADDesignObject]\n[#TYPE:QCADStretchyObject]\ngrid_spacing={grid}\n[#TYPE:QCADSubstrate]\n[#TYPE:QCADLayer]\n");
            let at = document.find("[TYPE:QCADLayer]").unwrap();
            document.insert_str(at, &substrate);
        }
    }
    let mut blocks = String::new();
    for (start, line) in lines.iter().enumerate() {
        if line.trim() != "[QCELL]" {
            continue;
        }
        let stop = lines[start + 1..]
            .iter()
            .position(|l| l.trim() == "[#QCELL]")
            .ok_or_else(|| format!("unclosed QCELL at line {}", start + 1))?
            + start
            + 1;
        let cell = &lines[start + 1..stop];
        let properties = &cell[..cell
            .iter()
            .position(|l| l.trim() == "[QDOT]")
            .ok_or("QCELL has no QDOT records")?];
        let x = number(properties, "x")?;
        let y = number(properties, "y")?;
        let w = number(properties, "cell_width")?;
        let h = number(properties, "cell_height")?;
        let clock = number(properties, "clock")?;
        let set = |name| {
            field(properties, name)
                .and_then(|v| v.parse::<i32>().ok())
                .is_some_and(|v| v != 0)
        };
        let role = if set("is_input") {
            "INPUT"
        } else if set("is_output") {
            "OUTPUT"
        } else if set("is_fixed") {
            "FIXED"
        } else {
            "NORMAL"
        };
        let (left, top) = (
            field(properties, "top_x").map_or(Ok(x - w / 2.), |_| number(properties, "top_x"))?,
            field(properties, "top_y").map_or(Ok(y - h / 2.), |_| number(properties, "top_y"))?,
        );
        let bx = field(properties, "bot_x")
            .map_or(Ok(w), |_| number(properties, "bot_x").map(|v| v - left))?;
        let by = field(properties, "bot_y")
            .map_or(Ok(h), |_| number(properties, "bot_y").map(|v| v - top))?;
        let dots = number(properties, "number_of_dots")?;
        blocks.push_str(&format!("[TYPE:QCADCell]\n[TYPE:QCADDesignObject]\nx={x}\ny={y}\nbSelected=FALSE\nclr.red=0\nclr.green=65535\nclr.blue=0\nbounding_box.xWorld={left}\nbounding_box.yWorld={top}\nbounding_box.cxWorld={bx}\nbounding_box.cyWorld={by}\n[#TYPE:QCADDesignObject]\ncell_options.cxCell={w}\ncell_options.cyCell={h}\ncell_options.dot_diameter=5\ncell_options.clock={clock}\ncell_options.mode=QCAD_CELL_MODE_NORMAL\ncell_options.ignore_energy=FALSE\ncell_function=QCAD_CELL_{role}\nnumber_of_dots={dots}\n"));
        for (i, line) in cell.iter().enumerate() {
            if line.trim() != "[QDOT]" {
                continue;
            }
            let end = cell[i + 1..]
                .iter()
                .position(|l| l.trim() == "[#QDOT]")
                .ok_or("unclosed QDOT")?
                + i
                + 1;
            blocks.push_str("[TYPE:CELL_DOT]\n");
            for field in &cell[i + 1..end] {
                blocks.push_str(field);
                blocks.push('\n');
            }
            blocks.push_str("[#TYPE:CELL_DOT]\n");
        }
        if let Some(label) = field(properties, "label") {
            blocks.push_str(&format!("[TYPE:QCADLabel]\n[TYPE:QCADDesignObject]\nx={x}\ny={}\nbSelected=FALSE\nclr.red=0\nclr.green=65535\nclr.blue=0\nbounding_box.xWorld={}\nbounding_box.yWorld={}\nbounding_box.cxWorld=18\nbounding_box.cyWorld=10\n[#TYPE:QCADDesignObject]\npsz={label}\n[#TYPE:QCADLabel]\n",y-h/2.-10.,x-9.,y-h/2.-15.));
        }
        blocks.push_str("[#TYPE:QCADCell]\n");
    }
    if blocks.is_empty() {
        return Err("legacy design contains no QCELL records".into());
    }
    let at = document.rfind("[#TYPE:QCADLayer]").unwrap();
    document.insert_str(at, &blocks);
    Design::parse(&document)
}
