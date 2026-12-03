use super::*;
use qcadesigner_rs::legacy::{AnnotationKind, Bounds};

pub(super) struct Drawing {
    pub open: bool,
    pub selected: Option<usize>,
    pub bounds: Bounds,
    pub kind: AnnotationKind,
    pub all_layers: bool,
    pub picking: bool,
    pub first_corner: Option<(f64, f64)>,
}
impl Default for Drawing {
    fn default() -> Self {
        Self {
            open: false,
            selected: None,
            bounds: Bounds {
                x: 0.,
                y: 0.,
                width: 40.,
                height: 20.,
            },
            kind: AnnotationKind::Label {
                text: String::new(),
                rgb: [65535; 3],
            },
            all_layers: false,
            picking: false,
            first_corner: None,
        }
    }
}
impl App {
    pub(super) fn drawing_window(&mut self, ctx: &egui::Context) {
        if !self.drawing.open {
            return;
        }
        let mut open = true;
        let mut refresh_grids = false;
        let mut update_rect = None;
        egui::Window::new("Drawing and clock regions")
            .open(&mut open)
            .show(ctx, |ui| {
                let entries = self.editor.design().annotations();
                let mut selected = self.drawing.selected.filter(|id| *id <= entries.len());
                egui::ComboBox::from_label("Object")
                    .selected_text(
                        selected.map_or_else(|| "New object".into(), |id| format!("Object {id}")),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected, None, "New object");
                        for (i, a) in entries.iter().enumerate() {
                            let title = match &a.kind {
                                AnnotationKind::Label { text, .. } => text.clone(),
                                AnnotationKind::Ruler { .. } => "Ruler".into(),
                                AnnotationKind::Substrate { spacing } => {
                                    format!("Substrate · {spacing} nm grid")
                                }
                                AnnotationKind::ClockRegion { phase } => {
                                    format!("Clock region · phase {phase}")
                                }
                            };
                            ui.selectable_value(
                                &mut selected,
                                Some(i + 1),
                                format!("{} · {title}", i + 1),
                            );
                        }
                    });
                if self.drawing.selected != selected {
                    self.drawing.selected = selected;
                    if let Some(id) = selected {
                        self.drawing.bounds = entries[id - 1].bounds;
                        self.drawing.kind = entries[id - 1].kind.clone();
                    }
                }
                ui.add_enabled_ui(self.job.is_none(), |ui| {
                    let draft = &mut self.drawing;
                    if draft.selected.is_none() {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    matches!(draft.kind, AnnotationKind::Label { .. }),
                                    "Label",
                                )
                                .clicked()
                            {
                                draft.kind = AnnotationKind::Label {
                                    text: String::new(),
                                    rgb: [65535; 3],
                                };
                            }
                            if ui
                                .selectable_label(
                                    matches!(draft.kind, AnnotationKind::ClockRegion { .. }),
                                    "Clock region",
                                )
                                .clicked()
                            {
                                draft.kind = AnnotationKind::ClockRegion { phase: 0 };
                            }
                            if ui
                                .selectable_label(
                                    matches!(draft.kind, AnnotationKind::Substrate { .. }),
                                    "Substrate",
                                )
                                .clicked()
                            {
                                draft.kind = AnnotationKind::Substrate { spacing: 20. };
                            }
                            if ui
                                .selectable_label(
                                    matches!(draft.kind, AnnotationKind::Ruler { .. }),
                                    "Ruler",
                                )
                                .clicked()
                            {
                                draft.kind = AnnotationKind::Ruler {
                                    rgb: [0, u16::MAX, u16::MAX],
                                };
                            }
                        });
                    }
                    match &mut draft.kind {
                        AnnotationKind::Ruler { .. } => {
                            ui.label(format!(
                                "Length: {} nm",
                                draft.bounds.width.max(draft.bounds.height)
                            ));
                        }

                        AnnotationKind::Substrate { spacing } => {
                            ui.horizontal(|ui| {
                                ui.label("Grid spacing (nm)");
                                ui.add(egui::DragValue::new(spacing).speed(0.5));
                            });
                        }

                        AnnotationKind::Label { text, rgb } => {
                            ui.text_edit_singleline(text);
                            let mut col = rgb.map(|v| (v >> 8) as u8);
                            if ui.color_edit_button_srgb(&mut col).changed() {
                                *rgb = col.map(|v| u16::from(v) * 257);
                            }
                        }
                        AnnotationKind::ClockRegion { phase } => {
                            ui.add(egui::Slider::new(phase, 0..=3).text("Phase"));
                        }
                    }
                    egui::Grid::new("annotation coordinates").show(ui, |ui| {
                        for (name, value) in [
                            ("Left (nm)", &mut draft.bounds.x),
                            ("Top (nm)", &mut draft.bounds.y),
                            ("Width (nm)", &mut draft.bounds.width),
                            ("Height (nm)", &mut draft.bounds.height),
                        ] {
                            ui.label(name);
                            ui.add(egui::DragValue::new(value).speed(1.));
                            ui.end_row();
                        }
                    });
                    if ui.button("Pick bounds on canvas").clicked() {
                        draft.picking = true;
                        draft.first_corner = None;
                        self.status =
                            "Click two opposite corners of the object. Esc cancels.".into();
                    }
                    if ui.button("Use viewport center").clicked() {
                        draft.bounds.x = self.camera.center.x as f64 - draft.bounds.width / 2.;
                        draft.bounds.y = self.camera.center.y as f64 - draft.bounds.height / 2.;
                    }
                    let update = ui.button(if selected.is_some() {
                        "Update object"
                    } else {
                        "Add object"
                    });
                    update_rect = Some(update.rect);
                    if update.clicked() {
                        let result = match selected {
                            Some(id) => self
                                .editor
                                .edit_annotation(id, draft.bounds, draft.kind.clone())
                                .map(|()| id),
                            None => self.editor.add_annotation(draft.bounds, draft.kind.clone()),
                        };
                        match result {
                            Ok(id) => {
                                draft.selected = Some(id);
                                refresh_grids =
                                    matches!(draft.kind, AnnotationKind::Substrate { .. });
                                self.status = format!("Saved drawing object {id}");
                            }
                            Err(e) => self.status = e,
                        }
                    }
                    if let Some(id) = selected {
                        if ui.button("Delete object").clicked() {
                            match self.editor.remove_annotation(id) {
                                Ok(()) => {
                                    draft.selected = None;
                                    refresh_grids =
                                        matches!(draft.kind, AnnotationKind::Substrate { .. });
                                }
                                Err(e) => self.status = e,
                            }
                        } else if matches!(draft.kind, AnnotationKind::ClockRegion { .. }) {
                            ui.checkbox(&mut draft.all_layers, "Apply to all cell layers");
                            if ui.button("Apply saved region to cells").clicked() {
                                match self.editor.apply_clock_region(
                                    id,
                                    (!draft.all_layers).then_some(self.layer),
                                ) {
                                    Ok(n) => self.status = format!("Applied phase to {n} cells"),
                                    Err(e) => self.status = e,
                                }
                            }
                        }
                    }
                });
            });
        if let Some(rect) = update_rect {
            self.record("update drawing object", rect);
        }
        if refresh_grids {
            self.refresh_grids();
        }
        self.drawing.open = open;
        if !open {
            self.drawing.picking = false;
            self.drawing.first_corner = None;
        }
    }

    pub(super) fn pick_annotation_corner(&mut self, point: (f64, f64)) {
        if let Some((x, y)) = self.drawing.first_corner {
            let width = (x - point.0).abs();
            let height = (y - point.1).abs();
            let ruler = matches!(self.drawing.kind, AnnotationKind::Ruler { .. });
            if (width == 0. && height == 0.) || (!ruler && (width == 0. || height == 0.)) {
                self.status = if ruler {
                    "Choose another ruler endpoint"
                } else {
                    "Choose a corner with a different X and Y"
                }
                .into();
                return;
            }
            self.drawing.bounds = Bounds {
                x: x.min(point.0),
                y: y.min(point.1),
                width,
                height,
            };
            self.drawing.first_corner = None;
            self.drawing.picking = false;
            self.status = "Bounds captured. Add or update the object to save them.".into();
        } else {
            self.drawing.first_corner = Some(point);
            self.status = "Click the opposite corner".into();
        }
    }
    pub(super) fn annotation_rect(&self, viewport: Rect, b: Bounds) -> Rect {
        Rect::from_two_pos(
            self.camera.screen(viewport, b.x, b.y),
            self.camera.screen(viewport, b.x + b.width, b.y + b.height),
        )
    }
    pub(super) fn paint_annotations(&self, painter: &egui::Painter, viewport: Rect, regions: bool) {
        for (i, a) in self
            .editor
            .preview_design()
            .annotations()
            .iter()
            .enumerate()
            .filter(|(_, a)| a.visible)
        {
            let rect = self.annotation_rect(viewport, a.bounds);
            if !rect.is_finite() || !rect.intersects(viewport) {
                continue;
            }
            let selected = self.drawing.open && self.drawing.selected == Some(i + 1);
            match &a.kind {
                AnnotationKind::Ruler { rgb } if !regions => {
                    paint_ruler(painter, rect, a.bounds, *rgb, selected)
                }

                AnnotationKind::Substrate { .. } if regions => {
                    let stroke = if selected {
                        Stroke::new(2.0_f32, Color32::YELLOW)
                    } else {
                        Stroke::new(1.0_f32, Color32::GRAY)
                    };
                    painter.rect_stroke(rect, 0., stroke, egui::StrokeKind::Inside);
                }

                AnnotationKind::ClockRegion { phase } if regions => {
                    let color = presentation::PHASE_COLORS[*phase];
                    painter.rect_filled(rect, 0., color.gamma_multiply(0.13));
                    painter.rect_stroke(
                        rect,
                        0.,
                        Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, color),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        rect.left_top() + Vec2::splat(3.),
                        egui::Align2::LEFT_TOP,
                        format!("Phase {phase}"),
                        egui::FontId::proportional(11.),
                        color,
                    );
                }
                AnnotationKind::Label { text, rgb } if !regions => {
                    let [r, g, b] = rgb.map(|v| (v >> 8) as u8);
                    if selected {
                        painter.rect_stroke(
                            rect,
                            0.,
                            Stroke::new(1.0_f32, Color32::YELLOW),
                            egui::StrokeKind::Inside,
                        );
                    }
                    painter.with_clip_rect(rect.intersect(viewport)).text(
                        rect.left_top(),
                        egui::Align2::LEFT_TOP,
                        text,
                        egui::FontId::proportional((rect.height() * 0.8).clamp(2., 160.)),
                        Color32::from_rgb(r, g, b),
                    );
                }
                _ => {}
            }
        }
    }
}

// Use the long axis for the scale, as the C drag tool does. Since the file has no
// drag-side flag, draw along the top or left side when reopening.
fn paint_ruler(painter: &egui::Painter, rect: Rect, bounds: Bounds, rgb: [u16; 3], selected: bool) {
    let vertical = bounds.height > bounds.width;
    let (length, pixels, axis, normal) = if vertical {
        (bounds.height, rect.height(), Vec2::Y, Vec2::X)
    } else {
        (bounds.width, rect.width(), Vec2::X, Vec2::Y)
    };
    if !pixels.is_finite() || pixels <= 0. {
        return;
    }
    let [r, g, b] = rgb.map(|c| (c >> 8) as u8);
    let ink = if selected {
        Color32::YELLOW
    } else {
        Color32::from_rgb(r, g, b)
    };
    let origin = rect.left_top();
    let end = origin + axis * pixels;
    let stroke = Stroke::new(1.0_f32, ink);
    painter.line_segment([origin, end], stroke);
    // Target C's ten-pixel minimum. Limit marks on mostly offscreen rulers.
    let spacing = 10_f64.powf(
        (length * (10. / f64::from(pixels)).max(0.01))
            .log10()
            .ceil(),
    );
    if spacing.is_finite() && spacing > 0. {
        for index in 0..=100 {
            let mark = f64::from(index) * spacing;
            if mark >= length {
                break;
            }
            let point = origin + axis * (pixels * (mark / length) as f32);
            let tick = if index % 10 == 0 { 9. } else { 5. };
            painter.line_segment([point, point + normal * tick], stroke);
        }
    }
    painter.line_segment([end, end + normal * 9.], stroke);
    painter.text(
        end + normal * 10.,
        egui::Align2::LEFT_TOP,
        format!("{length} nm"),
        egui::FontId::proportional(11.),
        ink,
    );
}
