use super::*;
use qcadesigner_rs::coherence::{Clock, DiagnosticOptions, Method};

fn time_field(ui: &mut egui::Ui, label: &str, value: &mut f64, unit: f64) {
    let mut display = *value / unit;
    ui.horizontal(|ui| {
        ui.label(label);
        if ui
            .add(
                egui::DragValue::new(&mut display)
                    .speed(0.01)
                    .max_decimals(8),
            )
            .changed()
        {
            *value = display * unit;
        }
    });
}
impl App {
    pub(super) fn dynamic_controls(&mut self, ui: &mut egui::Ui) {
        let selected = self.selected();
        let d = &mut self.dynamic[self.engine - 1];
        time_field(ui, "Duration (ps)", &mut d.duration, 1e-12);
        time_field(ui, "Time step (fs)", &mut d.dt, 1e-15);
        time_field(ui, "Relaxation (fs)", &mut d.relaxation, 1e-15);
        ui.horizontal(|ui| {
            ui.label("Temperature (K)");
            ui.add(egui::DragValue::new(&mut d.temperature).speed(0.01));
        });
        egui::ComboBox::from_label("Integrator")
            .selected_text(format!("{:?}", d.method))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut d.method, Method::Euler, "Euler");
                ui.selectable_value(&mut d.method, Method::ComponentRk4, "Component RK4");
            });
        if d.energy {
            ui.horizontal(|ui| {
                if let Some(id) = selected {
                    if ui.button(format!("Trace c{id:04}")).clicked() {
                        d.diagnostic = Some(DiagnosticOptions {
                            cell: id,
                            stride: 1,
                        });
                    }
                }
                if let Some(trace) = d.diagnostic {
                    ui.label(format!("Tracing c{:04}", trace.cell));
                    if ui.button("Clear").clicked() {
                        d.diagnostic = None;
                    }
                }
            });
            if let Some(trace) = &mut d.diagnostic {
                ui.horizontal(|ui| {
                    ui.label("Diagnostic stride (steps)");
                    ui.add(egui::DragValue::new(&mut trace.stride).range(1..=100_000_000));
                });
            }

            time_field(ui, "Clock period (ps)", &mut d.period, 1e-12);
            time_field(ui, "Input period (ps)", &mut d.input_period, 1e-12);
            time_field(ui, "Slope time (ps)", &mut d.slope, 1e-12);
            egui::ComboBox::from_label("Clock shape")
                .selected_text(format!("{:?}", d.clock))
                .show_ui(ui, |ui| {
                    for (shape, name) in [
                        (Clock::Gaussian, "Gaussian"),
                        (Clock::Cosine, "Cosine"),
                        (Clock::Ramp, "Ramp"),
                    ] {
                        ui.selectable_value(&mut d.clock, shape, name);
                    }
                });
            ui.checkbox(&mut d.zero_mode, "Use zero-polarization input intervals");
        }
    }
    pub(super) fn vector_controls(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.use_vectors, "Use vector table");
        if !self.use_vectors {
            return;
        }
        let input_ids: Vec<_> = self
            .editor
            .design()
            .cells
            .iter()
            .filter(|c| c.function == Function::Input)
            .map(|c| c.identifier())
            .collect();
        ui.label(format!("Inputs in file order: {}", input_ids.join(", ")));
        ui.horizontal(|ui| {
            if ui.button("Open table…").clicked() {
                self.prompt_file(FileAction::OpenVectors);
            }
            if ui.button("Save table…").clicked() {
                self.prompt_file(FileAction::SaveVectors);
            }
        });
        ui.label("First bit row enables inputs. Following rows set the vectors.");
        ui.add(
            egui::TextEdit::multiline(&mut self.vector_text)
                .code_editor()
                .desired_rows(4),
        );
        if self.engine != 2 {
            ui.horizontal(|ui| {
                ui.label("Cycles per row");
                ui.add(egui::DragValue::new(&mut self.vector_cycles).range(1..=100000));
            });
        }
    }
}
