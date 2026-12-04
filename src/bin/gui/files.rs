use super::*;
use qcadesigner_rs::print::{self, Options};
use std::{fs, io::BufWriter, path::Path};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileAction {
    Open,
    SaveAs,
    Print,
    Diagnostic,
    OpenGraph,
    SaveGraph,
    OpenVectors,
    SaveVectors,
    New,
    Close,
}
impl FileAction {
    fn title(self) -> &'static str {
        match self {
            Self::Open => "Open circuit",
            Self::SaveAs => "Save circuit as",
            Self::Print => "Print-ready page",
            Self::Diagnostic => "Export selected-cell diagnostics",
            Self::OpenGraph => "Open graph",
            Self::SaveGraph => "Save graph",
            Self::OpenVectors => "Open vector table",
            Self::SaveVectors => "Save vector table",
            Self::New => "New circuit",
            Self::Close => "Close application",
        }
    }
    fn file(self) -> bool {
        !matches!(self, Self::New | Self::Close)
    }
    fn writing(self) -> bool {
        matches!(
            self,
            Self::SaveAs | Self::Print | Self::Diagnostic | Self::SaveGraph | Self::SaveVectors
        )
    }
}

pub(super) struct FilePrompt {
    action: FileAction,
    path: String,
    confirmed: bool,
    error: Option<String>,
    print: Options,
}
impl App {
    pub(super) fn prompt_file(&mut self, action: FileAction) {
        let path = match action {
            FileAction::Open => String::new(),
            FileAction::SaveAs => "edited.qca".into(),
            FileAction::Print => "circuit.html".into(),
            FileAction::Diagnostic => "cell-diagnostic.csv".into(),
            FileAction::SaveGraph => "waveforms.sim".into(),
            FileAction::SaveVectors => "inputs.vt".into(),
            _ => String::new(),
        };
        self.file_prompt = Some(FilePrompt {
            action,
            path,
            confirmed: false,
            error: None,
            print: Options::default(),
        });
    }
    pub(super) fn file_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut prompt) = self.file_prompt.take() else {
            return;
        };
        let mut finish = false;
        let response = egui::Modal::new(egui::Id::new("file_action")).show(ctx, |ui| {
            ui.heading(prompt.action.title());
            let changing = matches!(
                prompt.action,
                FileAction::Open | FileAction::New | FileAction::Close
            );
            let discard = changing && self.editor.is_dirty();
            if prompt.action.file() {
                ui.label("Path");
                let entry = ui.text_edit_singleline(&mut prompt.path);
                self.record("file path", entry.rect);
                if entry.changed() {
                    prompt.confirmed = false;
                    prompt.error = None;
                }
                if ui.button("Browse…").clicked() {
                    let picker = rfd::FileDialog::new();
                    let chosen = if prompt.action.writing() {
                        picker.set_file_name(&prompt.path).save_file()
                    } else {
                        picker.pick_file()
                    };
                    if let Some(path) = chosen {
                        prompt.path = path.to_string_lossy().into_owned();
                        prompt.confirmed = false;
                        prompt.error = None;
                    }
                }
            }
            if prompt.action == FileAction::Print {
                ui.checkbox(&mut prompt.print.landscape, "Landscape");
                ui.checkbox(&mut prompt.print.monochrome, "Monochrome");
                let mut custom = prompt.print.custom_paper_mm.is_some();
                ui.add_enabled(
                    !custom,
                    egui::Checkbox::new(&mut prompt.print.letter, "US Letter"),
                );
                let custom_toggle = ui.checkbox(&mut custom, "Custom paper size");
                self.record("file custom paper", custom_toggle.rect);
                if custom_toggle.changed() {
                    prompt.print.custom_paper_mm = custom.then(|| prompt.print.preset_paper_mm());
                    if custom {
                        prompt.print.letter = false;
                    }
                    prompt.error = None;
                }
                if let Some([width, height]) = &mut prompt.print.custom_paper_mm {
                    ui.label("Dimensions in mm before landscape rotation");
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        let width = ui.add(egui::DragValue::new(width).speed(1.));
                        self.record("file paper width", width.rect);
                        ui.label("Height");
                        let height = ui.add(egui::DragValue::new(height).speed(1.));
                        self.record("file paper height", height.rect);
                        if width.changed() || height.changed() {
                            prompt.error = None;
                        }
                    });
                }
                let layer_picker = ui.collapsing("Layers to print", |ui| {
                    let mut selected = Vec::new();
                    let mut changed = false;
                    let mut second_layer = None;
                    egui::ScrollArea::vertical()
                        .max_height(135.)
                        .show(ui, |ui| {
                            for (index, layer) in
                                self.editor.design().document_layers().iter().enumerate()
                            {
                                let mut include = prompt
                                    .print
                                    .layers
                                    .as_ref()
                                    .map_or(layer.visible, |layers| layers.contains(&index));
                                let label = format!("{}. {}", index + 1, layer.name);
                                let check = ui.checkbox(&mut include, label);
                                if index == 1 {
                                    second_layer = Some(check.rect);
                                }
                                changed |= check.changed();
                                if include {
                                    selected.push(index);
                                }
                            }
                        });
                    if let Some(rect) = second_layer {
                        self.record("file print second layer", rect);
                    }
                    if changed {
                        prompt.print.layers = Some(selected);
                        prompt.error = None;
                    }
                });
                self.record("file print layers", layer_picker.header_response.rect);
                ui.label("Margins (mm)");
                let margins = &mut prompt.print.margins;
                egui::Grid::new("print margins").show(ui, |ui| {
                    for (index, (edge, margin)) in [
                        ("Top", &mut margins.top),
                        ("Right", &mut margins.right),
                        ("Bottom", &mut margins.bottom),
                        ("Left", &mut margins.left),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        ui.label(edge);
                        let control = ui.add(egui::DragValue::new(margin).speed(0.1));
                        if edge == "Left" {
                            self.record("file margin left", control.rect);
                        }
                        if index % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
                let mut tiled = prompt.print.tiles.is_some();
                let toggle = ui.checkbox(&mut tiled, "Tile across sheets");
                self.record("file tile", toggle.rect);
                if toggle.changed() {
                    prompt.print.tiles = tiled.then_some(print::Tiles {
                        sizing: print::TileSizing::Fit {
                            columns: 2,
                            rows: 1,
                        },
                        center: true,
                        order: print::PageOrder::Across,
                    });
                }
                if let Some(tiles) = &mut prompt.print.tiles {
                    let mut fixed = matches!(tiles.sizing, print::TileSizing::Fixed { .. });
                    let mode = ui.checkbox(&mut fixed, "Use fixed scale");
                    self.record("file fixed scale", mode.rect);
                    if mode.changed() {
                        tiles.sizing = if fixed {
                            print::TileSizing::Fixed { mm_per_nm: 1. }
                        } else {
                            print::TileSizing::Fit {
                                columns: 2,
                                rows: 1,
                            }
                        };
                    }
                    match &mut tiles.sizing {
                        print::TileSizing::Fit { columns, rows } => {
                            ui.horizontal(|ui| {
                                ui.label("Columns");
                                ui.add(
                                    egui::DragValue::new(columns).range(1..=print::MAX_TILED_PAGES),
                                );
                                ui.label("Rows");
                                ui.add(
                                    egui::DragValue::new(rows).range(1..=print::MAX_TILED_PAGES),
                                );
                            });
                        }
                        print::TileSizing::Fixed { mm_per_nm } => {
                            ui.horizontal(|ui| {
                                ui.label("Scale (mm on paper per nm in design)");
                                ui.add(egui::DragValue::new(mm_per_nm).speed(0.01));
                            });
                        }
                    }
                    ui.checkbox(&mut tiles.center, "Center on sheets");
                    ui.horizontal(|ui| {
                        ui.label("Page order");
                        ui.selectable_value(
                            &mut tiles.order,
                            print::PageOrder::Across,
                            "Across first",
                        );
                        ui.selectable_value(&mut tiles.order, print::PageOrder::Down, "Down first");
                    });
                }
            }
            let path = PathBuf::from(prompt.path.trim());
            let overwrite = prompt.action.writing() && path.exists();
            if discard {
                let check = ui.checkbox(&mut prompt.confirmed, "Discard unsaved circuit changes");
                self.record("file discard", check.rect);
            }
            if overwrite {
                ui.checkbox(&mut prompt.confirmed, "Replace the existing file");
            }
            if let Some(error) = &prompt.error {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                self.record("file cancel", cancel.rect);
                if cancel.clicked() {
                    finish = true;
                }
                let allow = (!discard && !overwrite || prompt.confirmed)
                    && (!prompt.action.file() || !prompt.path.trim().is_empty());
                let submit = ui.add_enabled(allow, egui::Button::new(prompt.action.title()));
                self.record("file submit", submit.rect);
                if submit.clicked() {
                    match self.perform_file(prompt.action, &path, &prompt.print, prompt.confirmed) {
                        Ok(()) => {
                            if prompt.action == FileAction::Close {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            finish = true;
                        }
                        Err(error) => prompt.error = Some(error),
                    }
                }
            });
        });
        if !finish && !response.should_close() {
            self.file_prompt = Some(prompt);
        }
    }
    fn perform_file(
        &mut self,
        action: FileAction,
        path: &Path,
        options: &Options,
        overwrite: bool,
    ) -> Result<(), String> {
        match action {
            FileAction::New => self.replace_document(Design::empty(), None),
            FileAction::Close => self.allow_close = true,
            FileAction::Open => {
                let design = Design::load(path)?;
                Grid::from_design(&design)?;
                self.replace_document(design, Some(path.to_owned()));
            }
            FileAction::SaveAs => {
                if self.editor.is_dragging() {
                    return Err("finish or cancel the drag before saving".into());
                }
                use std::io::Write;
                export_file(path, overwrite)?
                    .write_all(self.editor.design().text().as_bytes())
                    .map_err(|e| e.to_string())?;
                self.editor.mark_saved();
                self.path = Some(path.to_owned());
                self.status = format!("Saved {}", path.display());
            }
            FileAction::Print => {
                let title = self
                    .path
                    .as_deref()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .unwrap_or("QCA design");
                let mut bytes = Vec::new();
                print::write_html(self.editor.design(), title, options.clone(), &mut bytes)?;
                use std::io::Write;
                export_file(path, overwrite)?
                    .write_all(&bytes)
                    .map_err(|e| e.to_string())?;
                self.status = format!("Exported {}", path.display());
            }
            FileAction::Diagnostic => {
                let trace = self
                    .result
                    .as_ref()
                    .and_then(|s| s.dynamics.as_ref())
                    .and_then(|info| info.diagnostic.as_ref())
                    .ok_or("run an energy simulation with a selected-cell trace first")?;
                trace.write_csv(BufWriter::new(export_file(path, overwrite)?))?;
                self.status = format!("Exported {}", path.display());
            }
            FileAction::OpenGraph => self.load_graph(path)?,
            FileAction::SaveGraph => {
                let graph = self.graph.as_ref().ok_or("open a graph before saving")?;
                graph.write(BufWriter::new(export_file(path, overwrite)?))?;
                self.status = format!("Saved {}", path.display());
            }
            FileAction::OpenVectors | FileAction::SaveVectors => {
                let width = self.editor.design().io(Function::Input).len();
                if action == FileAction::OpenVectors {
                    let contents = fs::read_to_string(path).map_err(|e| e.to_string())?;
                    VectorTable::parse(&contents, width)?;
                    self.vector_text = contents;
                    self.use_vectors = true;
                } else {
                    VectorTable::parse(&self.vector_text, width)?;
                    use std::io::Write;
                    export_file(path, overwrite)?
                        .write_all(self.vector_text.as_bytes())
                        .map_err(|e| e.to_string())?;
                    self.status = format!("Saved {}", path.display());
                }
            }
        }
        Ok(())
    }
}

fn export_file(path: &Path, overwrite: bool) -> Result<fs::File, String> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(!overwrite)
        .create(overwrite)
        .truncate(overwrite)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}
