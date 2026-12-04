use super::*;
use qcadesigner_rs::graph::Graph;
impl App {
    pub(super) fn edit_menu(&mut self, ui: &mut egui::Ui) {
        let selected = !self.editor.selection().is_empty();
        if ui
            .add_enabled(selected, egui::Button::new("Copy cells"))
            .clicked()
        {
            match self.editor.copy() {
                Ok(clip) => {
                    self.clip = Some(clip);
                    self.status = "Copied selected cells".into();
                }
                Err(e) => self.status = e,
            }
            ui.close_menu();
        }
        if ui
            .add_enabled(self.clip.is_some(), egui::Button::new("Paste at offset"))
            .clicked()
        {
            let (dx, dy) = if self.dx == 0. && self.dy == 0. {
                (0., self.grid().spacing)
            } else {
                (self.dx, self.dy)
            };
            let res = self
                .editor
                .paste(self.clip.as_ref().unwrap(), self.layer, dx, dy);
            if res.is_ok() {
                self.read_properties();
            }
            self.command_result(res);
            ui.close_menu();
        }
        if ui
            .add_enabled(selected, egui::Button::new("Rotate dots 45°"))
            .clicked()
        {
            let res = self.editor.rotate_dots(45.);
            self.command_result(res);
            ui.close_menu();
        }
        if let Some(id) = self.selected() {
            let mut ignored = self.editor.design().cell(id).is_ok_and(|c| c.ignore_energy);
            if ui
                .checkbox(&mut ignored, "Exclude selected cells from energy total")
                .changed()
            {
                let result = self.editor.set_ignore_energy(ignored);
                self.command_result(result);
                ui.close_menu();
            }
        }
        ui.separator();
        ui.label("Layer or bus name");
        ui.text_edit_singleline(&mut self.group_name);
        if ui.button("Add cell layer").clicked() {
            match self.editor.add_layer(&self.group_name) {
                Ok(i) => {
                    self.layer = i;
                    self.sync_layers();
                }
                Err(e) => self.status = e,
            }
            ui.close_menu();
        }
        ui.horizontal(|ui| {
            if ui.button("Rename layer").clicked() {
                let result = self.editor.rename_layer(self.layer, &self.group_name);
                self.command_result(result);
                ui.close_menu();
            }
            if ui.button("Remove empty layer").clicked() {
                let result = self.editor.remove_empty_layer(self.layer);
                if result.is_ok() {
                    self.sync_layers();
                }
                self.command_result(result);
                ui.close_menu();
            }
        });
        ui.horizontal(|ui| {
            for (name, to) in [
                ("Move layer up", self.layer.checked_sub(1)),
                (
                    "Move layer down",
                    self.layer
                        .checked_add(1)
                        .filter(|v| *v < self.editor.design().layers.len()),
                ),
            ] {
                if ui
                    .add_enabled(to.is_some(), egui::Button::new(name))
                    .clicked()
                {
                    let target = to.unwrap();
                    let res = self.editor.move_layer(self.layer, target);
                    if res.is_ok() {
                        self.layer = target;
                        self.sync_layers();
                    }
                    self.command_result(res);
                    ui.close_menu();
                }
            }
        });
        if ui
            .add_enabled(selected, egui::Button::new("Group selected I/O as bus"))
            .clicked()
        {
            let ids: Vec<_> = self.editor.selection().iter().copied().collect();
            let res = self.editor.define_bus(&self.group_name, &ids);
            self.command_result(res);
            ui.close_menu();
        }
        if let Ok(buses) = self.editor.design().buses() {
            for bus in buses {
                ui.horizontal(|ui| {
                    ui.label(format!("{} {:?}", bus.name, bus.members));
                    if ui.button("Ungroup").clicked() {
                        let res = self.editor.remove_bus(&bus.name);
                        self.command_result(res);
                        ui.close_menu();
                    }
                });
            }
        }
    }
    pub(super) fn sync_layers(&mut self) {
        self.show_layers = self
            .editor
            .design()
            .layers
            .iter()
            .map(|l| l.status != 2)
            .collect();
        self.layer = self.layer.min(self.show_layers.len().saturating_sub(1));
    }
    pub(super) fn load_graph(&mut self, path: &std::path::Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let graph = Graph::parse(&text)?;
        self.graph = Some(graph);
        self.cursor = 0;
        self.graph_zoom = 1;
        Ok(())
    }

    pub(super) fn graph_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Open graph…").clicked() {
            self.prompt_file(FileAction::OpenGraph);
            ui.close_menu();
        }
        if ui
            .add_enabled(
                self.result.is_some(),
                egui::Button::new("View simulation graph"),
            )
            .clicked()
        {
            self.show_result_graph();
            ui.close_menu();
        }
    }
    pub(super) fn show_result_graph(&mut self) {
        if let Some(s) = &self.result {
            match Graph::from_simulation(s, self.editor.design()) {
                Ok(g) => {
                    self.graph = Some(g);
                    self.cursor = 0;
                }
                Err(e) => self.status = e,
            }
        }
    }
    pub(super) fn graph_window(&mut self, ctx: &egui::Context) {
        let Some(g) = &mut self.graph else { return };
        let mut open = true;
        let mut save = false;
        egui::Window::new("Waveforms")
            .open(&mut open)
            .default_width(580.)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    save = ui.button("Save graph…").clicked();
                    ui.label(format!("{} samples", g.samples));
                });
                ui.add(egui::Slider::new(&mut self.cursor, 0..=g.samples - 1).text("Cursor"));
                ui.add(egui::Slider::new(&mut self.graph_zoom, 1..=64).text("Zoom"));
                let length = g.samples.div_ceil(self.graph_zoom).max(2).min(g.samples);
                let start = self
                    .cursor
                    .saturating_sub(length / 2)
                    .min(g.samples - length);
                match g.bus_waveforms(start..start + length, self.bus_threshold) {
                    Ok(buses) if !buses.is_empty() => {
                        ui.add(
                            egui::Slider::new(&mut self.bus_threshold, 0.01..=1.)
                                .text("Bus threshold"),
                        );
                        for bus in buses {
                            let value = bus
                                .segments
                                .iter()
                                .find(|segment| segment.samples.contains(&self.cursor))
                                .map_or("", |segment| segment.value.as_str());
                            ui.label(format!("{}   {value}", bus.name));
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 30.),
                                egui::Sense::click_and_drag(),
                            );
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 0., Color32::from_gray(22));
                            if let Some(pos) = response.interact_pointer_pos() {
                                let fraction = ((pos.x - rect.left()) / rect.width()).clamp(0., 1.);
                                self.cursor =
                                    start + ((fraction * length as f32) as usize).min(length - 1);
                            }
                            let screen = |sample| {
                                rect.left() + rect.width() * (sample - start) as f32 / length as f32
                            };
                            for segment in bus.segments {
                                let left = screen(segment.samples.start);
                                let right = screen(segment.samples.end);
                                let top = rect.top() + 4.;
                                let bottom = rect.bottom() - 4.;
                                let mid = rect.center().y;
                                let corner = ((right - left) * 0.2).min(5.);
                                let color = if segment.value.contains('?') {
                                    Color32::GOLD
                                } else {
                                    Color32::LIGHT_GREEN
                                };
                                painter.add(egui::Shape::closed_line(
                                    vec![
                                        Pos2::new(left, mid),
                                        Pos2::new(left + corner, top),
                                        Pos2::new(right - corner, top),
                                        Pos2::new(right, mid),
                                        Pos2::new(right - corner, bottom),
                                        Pos2::new(left + corner, bottom),
                                    ],
                                    Stroke::new(1.0_f32, color),
                                ));
                                if right - left > 8. * segment.value.len() as f32 + 6. {
                                    painter.text(
                                        Pos2::new((left + right) / 2., mid),
                                        egui::Align2::CENTER_CENTER,
                                        segment.value,
                                        egui::FontId::monospace(12.),
                                        color,
                                    );
                                }
                            }
                            painter.vline(
                                screen(self.cursor),
                                rect.y_range(),
                                Stroke::new(1.0_f32, Color32::GRAY),
                            );
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        ui.label(e);
                    }
                }
                for (is_clock, t) in g
                    .traces
                    .iter_mut()
                    .map(|s| (false, s))
                    .chain(g.clocks.iter_mut().map(|s| (true, s)))
                {
                    ui.checkbox(
                        &mut t.visible,
                        format!(
                            "{}   {:.5e}{}",
                            t.label,
                            t.values[self.cursor],
                            if is_clock { " J" } else { "" }
                        ),
                    );
                    if !t.visible {
                        continue;
                    }
                    let (r, response) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 54.),
                        egui::Sense::click_and_drag(),
                    );
                    let p = ui.painter_at(r);
                    p.rect_filled(r, 0., Color32::from_gray(22));
                    if let Some(pos) = response.interact_pointer_pos() {
                        self.cursor = start
                            + (((pos.x - r.left()) / r.width()).clamp(0., 1.) * (length - 1) as f32)
                                .round() as usize;
                    }
                    let values = &t.values[start..start + length];
                    let (lo, hi) = if is_clock {
                        values
                            .iter()
                            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
                                (a.min(v), b.max(v))
                            })
                    } else {
                        (-1., 1.)
                    };
                    let points = (0..length)
                        .step_by(length.div_ceil(1500))
                        .chain(std::iter::once(length - 1))
                        .map(|i| {
                            Pos2::new(
                                r.left() + r.width() * i as f32 / (length - 1).max(1) as f32,
                                r.bottom()
                                    - r.height()
                                        * (0.05
                                            + 0.9
                                                * ((values[i] - lo)
                                                    / (hi - lo).max(f64::MIN_POSITIVE))
                                                    as f32),
                            )
                        })
                        .collect();
                    p.add(egui::Shape::line(
                        points,
                        Stroke::new(1.3_f32, Color32::LIGHT_GREEN),
                    ));
                    let x = r.left()
                        + r.width() * (self.cursor - start) as f32 / (length - 1).max(1) as f32;
                    p.vline(x, r.y_range(), Stroke::new(1.0_f32, Color32::GRAY));
                }
            });
        if !open {
            self.graph = None;
        } else if save {
            self.prompt_file(FileAction::SaveGraph);
        }
    }
}
