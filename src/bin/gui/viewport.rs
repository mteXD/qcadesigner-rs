use eframe::egui::{Pos2, Rect, Vec2};

#[derive(Debug, Clone)]
pub struct Camera {
    pub zoom: f32,
    pub center: Vec2,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            zoom: 2.,
            center: Vec2::ZERO,
        }
    }
}
impl Camera {
    pub fn zoom_at(&mut self, rect: Rect, anchor: Pos2, factor: f32) {
        let old = self.zoom;
        let new = (old * factor).clamp(0.02, 100.);
        self.center += (anchor - rect.center()) * (1. / old - 1. / new);
        self.zoom = new;
    }
    pub fn screen(&self, rect: Rect, x: f64, y: f64) -> Pos2 {
        rect.center() + (Vec2::new(x as f32, y as f32) - self.center) * self.zoom
    }
    pub fn world(&self, rect: Rect, pos: Pos2) -> (f64, f64) {
        let v = self.center + (pos - rect.center()) / self.zoom;
        (v.x as f64, v.y as f64)
    }
}

use super::{presentation, Action, App};
use eframe::egui::{self, Color32, Key, PointerButton, Stroke};
use qcadesigner_rs::{
    editor::Grid,
    legacy::{Cell, NewCell},
};

const MAX_STROKE_CELLS: usize = 256;

pub(super) struct PaintStroke {
    last: Pos2,
    sites: Vec<(f64, f64)>,
}

impl PaintStroke {
    fn extend(&mut self, camera: &Camera, grid: Grid, viewport: Rect, pos: Pos2) {
        let pos = pos.clamp(viewport.min, viewport.max);
        let (x0, y0) = camera.world(viewport, self.last);
        let (x1, y1) = camera.world(viewport, pos);
        let (Ok((x0, y0)), Ok((x1, y1))) = (grid.snap(x0, y0), grid.snap(x1, y1)) else {
            return;
        };
        let steps = (((x1 - x0).abs().max((y1 - y0).abs()) / grid.spacing).round() as usize).max(1);
        for step in 0..=steps.min(MAX_STROKE_CELLS) {
            if self.sites.len() >= MAX_STROKE_CELLS {
                break;
            }
            let t = step as f64 / steps as f64;
            if let Ok(site) = grid.snap(x0 + t * (x1 - x0), y0 + t * (y1 - y0)) {
                if !self.sites.contains(&site) {
                    self.sites.push(site);
                }
            }
        }
        self.last = pos;
    }
}

impl App {
    pub(super) fn fit_view(&mut self, rect: Rect, selected_only: bool) {
        let mut bounds = Rect::NOTHING;
        for c in &self.editor.design().cells {
            if (selected_only && !self.editor.selection().contains(&c.id)) || !self.visible(c.layer)
            {
                continue;
            }
            bounds = bounds.union(Rect::from_center_size(
                Pos2::new(c.x as f32, c.y as f32),
                Vec2::new(c.width as f32, c.height as f32),
            ));
        }
        if !selected_only {
            let fit_substrates = self.editor.design().cells.is_empty();
            for a in self.editor.design().annotations().iter().filter(|a| {
                a.visible
                    && (fit_substrates
                        || !matches!(
                            a.kind,
                            qcadesigner_rs::legacy::AnnotationKind::Substrate { .. }
                        ))
            }) {
                bounds = bounds.union(Rect::from_min_size(
                    Pos2::new(a.bounds.x as f32, a.bounds.y as f32),
                    Vec2::new(a.bounds.width as f32, a.bounds.height as f32),
                ));
            }
        }
        if bounds.is_finite() && bounds.is_positive() {
            self.camera.center = bounds.center().to_vec2();
            self.camera.zoom = (rect.width() / (bounds.width() + 40.))
                .min(rect.height() / (bounds.height() + 40.))
                .clamp(0.02, 100.);
        }
    }
    fn visible(&self, layer: usize) -> bool {
        self.show_layers.get(layer).copied().unwrap_or(true)
    }
    fn cell_rect(&self, viewport: Rect, cell: &Cell) -> Rect {
        Rect::from_center_size(
            self.camera.screen(viewport, cell.x, cell.y),
            Vec2::new(cell.width as f32, cell.height as f32) * self.camera.zoom,
        )
    }
    fn hit(&self, r: Rect, pos: Pos2) -> Option<usize> {
        self.editor
            .preview_design()
            .cells
            .iter()
            .rev()
            .filter(|c| self.visible(c.layer))
            .find(|c| self.cell_rect(r, c).contains(pos))
            .map(|c| c.id)
    }
    fn select_at(&mut self, r: Rect, pos: Pos2, additive: bool) {
        let hit = self.hit(r, pos);
        let mut ids = if additive {
            self.editor.selection().clone()
        } else {
            Default::default()
        };
        if let Some(id) = hit {
            if !ids.insert(id) {
                ids.remove(&id);
            }
        }
        let _ = self.editor.select(ids);
        self.read_properties();
    }
    pub(super) fn viewport(&mut self, ui: &mut egui::Ui) {
        let (r, response) = ui.allocate_exact_size(
            ui.available_size().max(Vec2::splat(1.)),
            egui::Sense::click_and_drag(),
        );
        self.record("viewport", r);
        if self.fit {
            self.fit_view(r, false);
            self.fit = false;
        }
        let keyboard = !ui.ctx().wants_keyboard_input() && self.file_prompt.is_none();
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if escape {
            let box_selecting = self.box_origin.take().is_some();
            let placing = self.paint_stroke.take().is_some();
            if self.drawing.picking {
                self.drawing.picking = false;
                self.drawing.first_corner = None;
                self.status = "Bounds selection cancelled".into();
            } else if self.editor.is_dragging() {
                self.editor.cancel_drag();
                self.drag_origin = None;
            } else if keyboard && !box_selecting && !placing {
                let _ = self.editor.select([]);
            }
        }
        let (ptr, space, shift) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.key_down(Key::Space),
                i.modifiers.shift,
            )
        });
        if response.hovered() && keyboard {
            let (ctrl, scroll, zoom, mid, left) = ui.input(|i| {
                (
                    i.modifiers.ctrl,
                    i.smooth_scroll_delta,
                    i.zoom_delta(),
                    i.pointer.button_down(PointerButton::Middle),
                    i.pointer.primary_down(),
                )
            });
            let anchor = ptr.unwrap_or(r.center());
            if (zoom - 1.).abs() > 0.001 {
                self.camera.zoom_at(r, anchor, zoom);
            } else if ctrl && scroll.y != 0. {
                self.camera.zoom_at(r, anchor, (scroll.y * 0.004).exp());
            } else {
                self.camera.center -= (if shift {
                    Vec2::new(scroll.y + scroll.x, 0.)
                } else {
                    scroll
                }) / self.camera.zoom;
            }
            if mid || (space && left) {
                if let (Some(last), Some(now)) = (self.pan_previous, ptr) {
                    self.camera.center -= (now - last) / self.camera.zoom;
                }
                self.pan_previous = ptr;
            } else {
                self.pan_previous = None;
            }
            let (plus, minus, zero, home, fit, arrows) = ui.input(|i| {
                (
                    i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
                    i.key_pressed(Key::Minus),
                    i.key_pressed(Key::Num0),
                    i.key_pressed(Key::Home),
                    i.key_pressed(Key::F),
                    Vec2::new(
                        (i.key_down(Key::ArrowRight) as i32 - i.key_down(Key::ArrowLeft) as i32)
                            as f32,
                        (i.key_down(Key::ArrowDown) as i32 - i.key_down(Key::ArrowUp) as i32)
                            as f32,
                    ),
                )
            });
            if ctrl && plus {
                self.camera.zoom_at(r, r.center(), 1.2);
            }
            if ctrl && minus {
                self.camera.zoom_at(r, r.center(), 1. / 1.2);
            }
            if ctrl && zero {
                self.camera.zoom_at(r, r.center(), 2. / self.camera.zoom);
            }
            if home {
                self.fit_view(r, false);
            }
            if fit {
                self.fit_view(r, true);
            }
            if arrows != Vec2::ZERO {
                self.camera.center +=
                    arrows * ui.input(|i| i.stable_dt).min(0.1) * (if shift { 900. } else { 300. })
                        / self.camera.zoom;
                ui.ctx().request_repaint();
            }
            if response.clicked_by(PointerButton::Primary) && !space && !escape {
                if let Some(pos) = ptr {
                    let empty = self.hit(r, pos).is_none();
                    let double = response.double_clicked_by(PointerButton::Primary)
                        && self.previous_primary_empty.is_some();
                    let quick_add = double && empty && self.previous_primary_empty == Some(true);
                    self.previous_primary_empty = Some(empty);
                    // A recognized double-click consumes its second click: never
                    // dispatch Delete/Select/Place as well as quick placement.
                    if self.drawing.picking {
                        self.previous_primary_empty = None;
                        if self.job.is_none() {
                            self.pick_annotation_corner(self.camera.world(r, pos));
                        }
                    } else if self.job.is_some() {
                        self.previous_primary_empty = None;
                    } else if double {
                        if quick_add && !self.editor.is_dragging() {
                            let (x, y) = self.camera.world(r, pos);
                            self.add_at(x, y);
                        }
                    } else {
                        match self.action {
                            Action::Add => {
                                let (x, y) = self.camera.world(r, pos);
                                self.add_at(x, y);
                            }
                            Action::Select => self.select_at(r, pos, shift),
                        }
                    }
                }
            }
        } else {
            self.pan_previous = None;
        }
        let can_edit = self.job.is_none() && self.file_prompt.is_none() && !self.drawing.picking;
        if can_edit
            && keyboard
            && ui.input(|i| i.key_pressed(Key::Delete))
            && !self.editor.is_dragging()
            && self.box_origin.is_none()
            && self.paint_stroke.is_none()
            && !self.editor.selection().is_empty()
        {
            self.delete_selected();
        }
        if can_edit
            && !self.editor.is_dragging()
            && self.box_origin.is_none()
            && self.paint_stroke.is_none()
        {
            if response.clicked_by(PointerButton::Secondary) {
                if let Some(pos) = ptr {
                    if self
                        .hit(r, pos)
                        .is_none_or(|id| !self.editor.selection().contains(&id))
                    {
                        self.select_at(r, pos, false);
                    }
                }
            }
            response.context_menu(|ui| {
                let delete = ui.add_enabled(
                    !self.editor.selection().is_empty(),
                    egui::Button::new("Delete selection"),
                );
                self.record("viewport context delete", delete.rect);
                if delete.clicked() {
                    self.delete_selected();
                    ui.close_menu();
                }
            });
        }
        if !can_edit || space {
            self.box_origin = None;
            self.paint_stroke = None;
        }
        // Drag initiation uses the press origin, not the threshold-crossing pointer.
        if response.drag_started_by(PointerButton::Primary)
            && !space
            && keyboard
            && !escape
            && can_edit
        {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                self.previous_primary_empty = None;
                if self.action == Action::Add {
                    self.paint_stroke = Some(PaintStroke {
                        last: origin,
                        sites: Vec::new(),
                    });
                } else if let Some(id) = self.hit(r, origin) {
                    if !self.editor.selection().contains(&id) {
                        self.select_at(r, origin, shift);
                    }
                    match self.editor.begin_drag() {
                        Ok(()) => self.drag_origin = Some(origin),
                        Err(e) => self.status = e,
                    }
                } else {
                    self.box_origin = Some((origin, shift));
                }
            }
        }
        let grid = self.grid();
        if let (Some(stroke), Some(pos)) = (&mut self.paint_stroke, ptr) {
            stroke.extend(&self.camera, grid, r, pos);
        }
        if response.drag_stopped_by(PointerButton::Primary) {
            if let Some((origin, additive)) = self.box_origin.take() {
                if let Some(pos) = ptr {
                    let area = Rect::from_two_pos(origin, pos.clamp(r.min, r.max));
                    let mut ids = if additive {
                        self.editor.selection().clone()
                    } else {
                        Default::default()
                    };
                    ids.extend(
                        self.editor
                            .design()
                            .cells
                            .iter()
                            .filter(|cell| {
                                self.visible(cell.layer) && area.intersects(self.cell_rect(r, cell))
                            })
                            .map(|cell| cell.id),
                    );
                    let _ = self.editor.select(ids);
                    self.read_properties();
                }
            }
            if let Some(stroke) = self.paint_stroke.take() {
                let properties = self.placement.placement_properties();
                let layer = self.layer;
                let result = self
                    .editor
                    .paint_cells(stroke.sites.into_iter().map(|(x, y)| {
                        let mut cell = NewCell::at(layer, x, y);
                        cell.properties = properties.clone();
                        cell
                    }))
                    .and_then(|ids| {
                        if !ids.is_empty() {
                            self.editor.select(ids)?;
                            self.read_properties();
                        }
                        Ok(())
                    });
                self.command_result(result);
            }
        }
        if self.editor.is_dragging() && !escape {
            if let (Some(origin), Some(pos), Some(id)) = (self.drag_origin, ptr, self.selected()) {
                let c = self.editor.design().cell(id).unwrap();
                let (cx, cy) = (c.x, c.y);
                let delta = (pos - origin) / self.camera.zoom;
                let preview = self
                    .grid()
                    .snap(cx + delta.x as f64, cy + delta.y as f64)
                    .and_then(|(x, y)| self.editor.preview_drag(x - cx, y - cy));
                if let Err(e) = preview {
                    self.status = e;
                }
            }
            if response.drag_stopped_by(PointerButton::Primary) {
                let r = self.editor.commit_drag();
                self.drag_origin = None;
                self.command_result(r);
            }
        }
        if ui.input(|i| i.pointer.primary_released()) && !response.hovered() {
            self.previous_primary_empty = None;
        }
        let p = ui.painter_at(r);
        p.rect_filled(r, 0., Color32::from_rgb(20, 24, 29));
        let spacing = grid.spacing as f32 * self.camera.zoom;
        if spacing >= 12. && spacing.is_finite() {
            let origin = self.camera.screen(r, grid.origin_x, grid.origin_y);
            let mut x = r.left() + (origin.x - r.left()).rem_euclid(spacing);
            while x < r.right() {
                p.line_segment(
                    [Pos2::new(x, r.top()), Pos2::new(x, r.bottom())],
                    Stroke::new(0.5_f32, Color32::from_gray(45)),
                );
                x += spacing;
            }
            let mut y = r.top() + (origin.y - r.top()).rem_euclid(spacing);
            while y < r.bottom() {
                p.line_segment(
                    [Pos2::new(r.left(), y), Pos2::new(r.right(), y)],
                    Stroke::new(0.5_f32, Color32::from_gray(45)),
                );
                y += spacing;
            }
        }
        self.paint_annotations(&p, r, true);
        for c in &self.editor.preview_design().cells {
            if !self.visible(c.layer) {
                continue;
            }
            let rendered = self
                .result
                .as_ref()
                .filter(|_| self.show_trace_charge)
                .and_then(|s| s.trace(c.id).ok())
                .map(|trace| {
                    let mut cell = c.clone();
                    let p =
                        trace.values[self.graph_sample.min(trace.values.len() - 1)].clamp(-1., 1.);
                    for (i, dot) in cell.dots.iter_mut().enumerate() {
                        dot.charge = 0.801088231e-19 * (if i % 2 == 0 { 1. + p } else { 1. - p });
                    }
                    cell
                });
            presentation::paint_cell(
                &p,
                rendered.as_ref().unwrap_or(c),
                &self.camera,
                r,
                self.editor.selection().contains(&c.id),
            );
        }
        self.paint_annotations(&p, r, false);
        if let (Some((origin, _)), Some(pos)) = (self.box_origin, ptr) {
            p.rect_stroke(
                Rect::from_two_pos(origin, pos.clamp(r.min, r.max)),
                0.,
                Stroke::new(1.0_f32, Color32::LIGHT_BLUE),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(stroke) = &self.paint_stroke {
            for &(x, y) in &stroke.sites {
                p.circle_filled(self.camera.screen(r, x, y), 3., Color32::LIGHT_BLUE);
            }
        }
        if self.drawing.picking {
            if let (Some((x, y)), Some(pos)) = (self.drawing.first_corner, ptr) {
                p.rect_stroke(
                    Rect::from_two_pos(self.camera.screen(r, x, y), pos),
                    0.,
                    Stroke::new(1.0_f32, Color32::YELLOW),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}
