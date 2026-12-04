//! GUI-independent editor state. Session IDs are never serialized; use
//! `Design::cell_index` when mapping them to simulation vector indices.
use crate::{
    legacy::{CellEdit, Design, NewCell},
    Result,
};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

/// Unique state identity for rejecting stale background simulation results.
/// Undo restores the old identity; unrelated editor instances never share it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Identity(u64);
fn fresh_identity() -> Identity {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    Identity(NEXT.fetch_add(1, Ordering::Relaxed))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub origin_x: f64,
    pub origin_y: f64,
    pub spacing: f64,
}
impl Grid {
    pub fn new(origin_x: f64, origin_y: f64, spacing: f64) -> Result<Self> {
        if ![origin_x, origin_y, spacing].iter().all(|n| n.is_finite()) || spacing <= 0. {
            return Err("grid requires finite origin and positive spacing".into());
        }
        Ok(Self {
            origin_x,
            origin_y,
            spacing,
        })
    }
    /// Matches QCADSubstrate::snap_point and NINT: ties away from zero,
    /// relative to the substrate's bounding-box origin.
    pub fn snap(self, x: f64, y: f64) -> Result<(f64, f64)> {
        Self::new(self.origin_x, self.origin_y, self.spacing)?;
        let snap = |v: f64, origin: f64| -> Result<f64> {
            let units = (v - origin) / self.spacing;
            // Upstream NINT casts to C int. Reject outside its defined domain.
            if !units.is_finite() || units.abs() > (i32::MAX - 1) as f64 {
                return Err("grid coordinate exceeds legacy integer range".into());
            }
            let result = origin + units.round() * self.spacing;
            if result.is_finite() {
                Ok(result)
            } else {
                Err("grid coordinate overflow".into())
            }
        };
        Ok((snap(x, self.origin_x)?, snap(y, self.origin_y)?))
    }
    pub fn from_design(design: &Design) -> Result<Vec<Self>> {
        design
            .substrate_grids()?
            .into_iter()
            .map(|(x, y, s)| Self::new(x, y, s))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Select,
    Place,
    Delete,
    Pan,
}

#[derive(Debug, Clone)]
struct State {
    design: Design,
    selection: BTreeSet<usize>,
    identity: Identity,
}

/// Owns the committed document, undo/redo, selection and transient drag preview.
/// All mutation goes through atomic commands. Render `preview_design()` during
/// a drag, but simulate/save only `design()`. A drag commits as one history step.
#[derive(Debug)]
pub struct Editor {
    state: State,
    undo: Vec<State>,
    redo: Vec<State>,
    saved: Identity,
    next_id: usize,
    tool: Tool,
    drag: Option<Design>,
}
impl Editor {
    pub fn new(design: Design) -> Self {
        let identity = fresh_identity();
        let next_id = design.next_id();
        Self {
            state: State {
                design,
                selection: BTreeSet::new(),
                identity,
            },
            undo: Vec::new(),
            redo: Vec::new(),
            saved: identity,
            next_id,
            tool: Tool::Select,
            drag: None,
        }
    }
    pub fn design(&self) -> &Design {
        &self.state.design
    }
    pub fn preview_design(&self) -> &Design {
        self.drag.as_ref().unwrap_or(self.design())
    }
    pub fn identity(&self) -> Identity {
        self.state.identity
    }
    pub fn is_dirty(&self) -> bool {
        self.saved != self.identity()
    }
    pub fn mark_saved(&mut self) {
        self.saved = self.identity();
    }
    pub fn save(&mut self, path: impl AsRef<Path>) -> Result<()> {
        if self.drag.is_some() {
            return Err("finish or cancel the drag before saving".into());
        }
        self.design().save(path)?;
        self.mark_saved();
        Ok(())
    }
    pub fn selection(&self) -> &BTreeSet<usize> {
        &self.state.selection
    }
    pub fn select(&mut self, ids: impl IntoIterator<Item = usize>) -> Result<()> {
        let ids: BTreeSet<_> = ids.into_iter().collect();
        for id in &ids {
            self.design().cell(*id)?;
        }
        self.cancel_drag();
        self.state.selection = ids;
        Ok(())
    }
    pub fn tool(&self) -> Tool {
        self.tool
    }
    pub fn set_tool(&mut self, tool: Tool) {
        self.cancel_drag();
        self.tool = tool;
    }
    fn commit(&mut self, mut candidate: Design) {
        candidate.reserve_ids_from(self.next_id);
        self.next_id = self.next_id.max(candidate.next_id());
        if candidate.text() == self.design().text() {
            return;
        }
        self.undo.push(self.state.clone());
        self.redo.clear();
        self.state
            .selection
            .retain(|id| candidate.cell(*id).is_ok());
        self.state.design = candidate;
        self.state.identity = fresh_identity();
    }
    fn transaction<T>(&mut self, op: impl FnOnce(&mut Design) -> Result<T>) -> Result<T> {
        if self.drag.is_some() {
            return Err("finish or cancel the drag before editing".into());
        }
        let mut candidate = self.design().clone();
        candidate.reserve_ids_from(self.next_id);
        let result = op(&mut candidate)?;
        self.commit(candidate);
        Ok(result)
    }
    pub fn add_cell(&mut self, cell: NewCell) -> Result<usize> {
        self.transaction(|d| d.add_cell(cell))
    }
    /// Paint one undoable stroke, skipping occupied sites on its destination layer.
    pub fn paint_cells(&mut self, cells: impl IntoIterator<Item = NewCell>) -> Result<Vec<usize>> {
        self.transaction(|design| {
            let mut ids = Vec::new();
            for new in cells {
                if design.cells.iter().any(|cell| {
                    cell.layer == new.layer
                        && (cell.x - new.x).abs() < (cell.width + new.width) / 2.
                        && (cell.y - new.y).abs() < (cell.height + new.height) / 2.
                }) {
                    continue;
                }
                ids.push(design.add_cell(new)?);
            }
            Ok(ids)
        })
    }
    pub fn delete_selection(&mut self) -> Result<()> {
        let ids: Vec<_> = self.selection().iter().copied().collect();
        self.transaction(|d| d.delete_cells(&ids))
    }
    pub fn edit_selection(&mut self, edit: CellEdit) -> Result<()> {
        let ids: Vec<_> = self.selection().iter().copied().collect();
        self.transaction(|d| {
            for id in ids {
                d.edit_cell_properties(id, edit.clone())?;
            }
            Ok(())
        })
    }
    pub fn translate_selection(&mut self, dx: f64, dy: f64) -> Result<()> {
        let ids: Vec<_> = self.selection().iter().copied().collect();
        self.transaction(|d| d.translate_cells(&ids, dx, dy))
    }
    pub fn set_ignore_energy(&mut self, ignored: bool) -> Result<()> {
        let ids: Vec<_> = self.selection().iter().copied().collect();
        self.transaction(|d| {
            for id in ids {
                d.set_ignore_energy(id, ignored)?;
            }
            Ok(())
        })
    }

    pub fn copy(&self) -> Result<crate::legacy::Clipboard> {
        self.design()
            .copy_cells(&self.selection().iter().copied().collect::<Vec<_>>())
    }
    pub fn paste(
        &mut self,
        clip: &crate::legacy::Clipboard,
        layer: usize,
        dx: f64,
        dy: f64,
    ) -> Result<()> {
        let ids = self.transaction(|d| d.paste(clip, layer, dx, dy))?;
        self.select(ids)
    }
    pub fn rotate_dots(&mut self, degrees: f64) -> Result<()> {
        let ids: Vec<_> = self.selection().iter().copied().collect();
        self.transaction(|d| d.rotate_dots(&ids, degrees))
    }
    pub fn add_layer(&mut self, name: &str) -> Result<usize> {
        self.transaction(|d| d.add_layer(name))
    }
    pub fn rename_layer(&mut self, layer: usize, name: &str) -> Result<()> {
        self.transaction(|d| d.rename_layer(layer, name))
    }
    pub fn remove_empty_layer(&mut self, layer: usize) -> Result<()> {
        self.transaction(|d| d.remove_empty_layer(layer))
    }
    pub fn move_layer(&mut self, from: usize, to: usize) -> Result<()> {
        self.transaction(|d| d.move_layer(from, to))
    }
    pub fn define_bus(&mut self, name: &str, ids: &[usize]) -> Result<()> {
        self.transaction(|d| d.define_bus(name, ids))
    }
    pub fn remove_bus(&mut self, name: &str) -> Result<()> {
        self.transaction(|d| d.remove_bus(name))
    }
    pub fn add_annotation(
        &mut self,
        bounds: crate::legacy::Bounds,
        kind: crate::legacy::AnnotationKind,
    ) -> Result<usize> {
        self.transaction(|d| d.add_annotation(bounds, kind))
    }
    pub fn edit_annotation(
        &mut self,
        id: usize,
        bounds: crate::legacy::Bounds,
        kind: crate::legacy::AnnotationKind,
    ) -> Result<()> {
        self.transaction(|d| d.edit_annotation(id, bounds, kind))
    }
    pub fn remove_annotation(&mut self, id: usize) -> Result<()> {
        self.transaction(|d| d.remove_annotation(id))
    }
    pub fn apply_clock_region(&mut self, id: usize, layer: Option<usize>) -> Result<usize> {
        self.transaction(|d| d.apply_clock_region(id, layer))
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        self.cancel_drag();
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.state, previous));
            true
        } else {
            false
        }
    }
    pub fn redo(&mut self) -> bool {
        self.cancel_drag();
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.state, next));
            true
        } else {
            false
        }
    }
    pub fn begin_drag(&mut self) -> Result<()> {
        if self.drag.is_some() || self.selection().is_empty() {
            return Err("drag requires a selection and no active drag".into());
        }
        self.drag = Some(self.design().clone());
        Ok(())
    }
    /// Absolute displacement from drag start, never incremental mouse deltas.
    /// Invalid preview leaves the last valid preview unchanged.
    pub fn preview_drag(&mut self, dx: f64, dy: f64) -> Result<()> {
        if self.drag.is_none() {
            return Err("no active drag".into());
        }
        let mut candidate = self.design().clone();
        let ids: Vec<_> = self.selection().iter().copied().collect();
        candidate.translate_cells(&ids, dx, dy)?;
        self.drag = Some(candidate);
        Ok(())
    }
    pub fn commit_drag(&mut self) -> Result<()> {
        let candidate = self.drag.take().ok_or("no active drag")?;
        self.commit(candidate);
        Ok(())
    }
    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
}
