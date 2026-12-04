use super::*;
use qcadesigner_rs::print::{self, InputUnit, Options, PaperPreset, PrinterJob};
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum PrintFormat {
    #[default]
    Html,
    PostScript,
}

impl PrintFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::PostScript => "PostScript",
        }
    }

    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Html => &["html", "htm"],
            Self::PostScript => &["ps"],
        }
    }

    fn has_file_name(path: &Path) -> bool {
        path.file_name().is_some()
            && !path.is_dir()
            && !path
                .as_os_str()
                .to_string_lossy()
                .ends_with(std::path::is_separator)
    }

    fn destination(self, path: &Path) -> Result<PathBuf, String> {
        if !Self::has_file_name(path) {
            return Err("Enter an output file name.".into());
        }
        let Some(extension) = path.extension().filter(|extension| !extension.is_empty()) else {
            return Ok(path.with_extension(self.extensions()[0]));
        };
        if self
            .extensions()
            .iter()
            .any(|expected| extension.eq_ignore_ascii_case(expected))
        {
            return Ok(path.to_path_buf());
        }
        Err(format!(
            "Use a .{} file name for {} export.",
            self.extensions()[0],
            self.name()
        ))
    }
}

pub(super) struct FilePrompt {
    action: FileAction,
    path: String,
    confirmed: bool,
    error: Option<String>,
    print: Options,
    print_format: PrintFormat,
    print_unit: InputUnit,
    print_to_queue: bool,
    print_queue: String,
}

enum Destination {
    File(PathBuf),
    Printer(PrinterJob),
}

pub(super) struct PendingPrint {
    queue: String,
    result: mpsc::Receiver<Result<(), String>>,
}

#[cfg(test)]
pub(super) type PrintTransport = Arc<dyn Fn(PrinterJob, &[u8]) -> Result<(), String> + Send + Sync>;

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
            print_format: PrintFormat::default(),
            print_unit: InputUnit::default(),
            print_to_queue: false,
            print_queue: String::new(),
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
            let printing = prompt.action == FileAction::Print;
            if printing && cfg!(target_os = "linux") {
                let was_to_queue = prompt.print_to_queue;
                ui.horizontal(|ui| {
                    ui.label("Destination");
                    ui.selectable_value(&mut prompt.print_to_queue, false, "File");
                    let printer = ui.selectable_value(&mut prompt.print_to_queue, true, "Printer");
                    self.record("file print printer", printer.rect);
                });
                if prompt.print_to_queue != was_to_queue {
                    prompt.confirmed = false;
                    prompt.error = None;
                }
                if prompt.print_to_queue {
                    ui.label("Printer queue (PostScript)");
                    let queue = ui.text_edit_singleline(&mut prompt.print_queue);
                    self.record("file print queue", queue.rect);
                    if queue.changed() {
                        prompt.error = None;
                    }
                }
            }
            let to_queue = printing && prompt.print_to_queue;
            if printing && !to_queue {
                let previous = prompt.print_format;
                ui.horizontal(|ui| {
                    ui.label("Format");
                    ui.selectable_value(&mut prompt.print_format, PrintFormat::Html, "HTML");
                    let ps = ui.selectable_value(
                        &mut prompt.print_format,
                        PrintFormat::PostScript,
                        "PostScript",
                    );
                    self.record("file print PostScript", ps.rect);
                });
                if prompt.print_format != previous {
                    let path = Path::new(prompt.path.trim());
                    if PrintFormat::has_file_name(path) {
                        prompt.path = path
                            .with_extension(prompt.print_format.extensions()[0])
                            .to_string_lossy()
                            .into_owned();
                    }
                    prompt.confirmed = false;
                    prompt.error = None;
                }
            }
            if prompt.action.file() && !to_queue {
                ui.label("Path");
                let entry = ui.text_edit_singleline(&mut prompt.path);
                self.record("file path", entry.rect);
                if entry.changed() {
                    prompt.confirmed = false;
                    prompt.error = None;
                }
                if ui.button("Browse…").clicked() {
                    let mut picker = rfd::FileDialog::new();
                    if prompt.action == FileAction::Print {
                        picker = picker.add_filter(
                            prompt.print_format.name(),
                            prompt.print_format.extensions(),
                        );
                    }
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
                let previous_preset = prompt.print.selected_paper();
                let mut selected = previous_preset;
                ui.add_enabled_ui(!custom, |ui| {
                    let picker = egui::ComboBox::from_label("Paper preset")
                        .selected_text(previous_preset.name())
                        .height(200.)
                        .show_ui(ui, |ui| {
                            for &preset in PaperPreset::ALL {
                                let item =
                                    ui.selectable_value(&mut selected, preset, preset.name());
                                if preset.name() == "Legal" {
                                    self.record("file paper Legal", item.rect);
                                }
                            }
                        });
                    self.record("file paper preset", picker.response.rect);
                });
                if previous_preset != selected {
                    prompt.print.paper_preset = Some(selected);
                    prompt.error = None;
                }
                let custom_toggle = ui.checkbox(&mut custom, "Custom paper size");
                self.record("file custom paper", custom_toggle.rect);
                if custom_toggle.changed() {
                    prompt.print.custom_paper_mm = custom.then(|| prompt.print.preset_paper_mm());
                    prompt.error = None;
                }
                ui.horizontal(|ui| {
                    ui.label("Units");
                    for unit in InputUnit::ALL {
                        let item = ui.selectable_value(&mut prompt.print_unit, unit, unit.symbol());
                        if unit == InputUnit::Inch {
                            self.record("file paper inches", item.rect);
                        }
                    }
                });
                let unit = prompt.print_unit;
                if let Some([width, height]) = &mut prompt.print.custom_paper_mm {
                    ui.label(format!(
                        "Dimensions ({}) before landscape rotation",
                        unit.symbol()
                    ));
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        let width = ui.add(length_input(width, unit, 1.));
                        self.record("file paper width", width.rect);
                        ui.label("Height");
                        let height = ui.add(length_input(height, unit, 1.));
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
                ui.label(format!("Margins ({})", unit.symbol()));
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
                        let control = ui.add(length_input(margin, unit, 0.1));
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
            let destination = if to_queue {
                PrinterJob::new(&prompt.print_queue, std::num::NonZeroU16::MIN)
                    .map(Destination::Printer)
            } else {
                let output = if printing && !path.as_os_str().is_empty() {
                    prompt.print_format.destination(&path)
                } else {
                    Ok(path.clone())
                };
                output.map(Destination::File)
            };
            let overwrite = prompt.action.writing()
                && matches!(&destination, Ok(Destination::File(path)) if path.exists());
            if discard {
                let check = ui.checkbox(&mut prompt.confirmed, "Discard unsaved circuit changes");
                self.record("file discard", check.rect);
            }
            if overwrite {
                let check = ui.checkbox(&mut prompt.confirmed, "Replace the existing file");
                self.record("file overwrite", check.rect);
            }
            match (&destination, &prompt.error) {
                (Err(error), _) | (_, Some(error)) => {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                (Ok(Destination::File(destination)), None) if *destination != path => {
                    ui.label(format!("Output file: {}", destination.display()));
                }
                _ => {}
            }
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                self.record("file cancel", cancel.rect);
                if cancel.clicked() {
                    finish = true;
                }
                let allow = match &destination {
                    Ok(Destination::Printer(_)) => self.pending_print.is_none(),
                    Ok(Destination::File(path)) => {
                        (!discard && !overwrite || prompt.confirmed)
                            && (!prompt.action.file() || !path.as_os_str().is_empty())
                    }
                    Err(_) => false,
                };
                let label = if to_queue {
                    if self.pending_print.is_some() {
                        "Submission in progress".into()
                    } else {
                        "Submit to printer".into()
                    }
                } else if printing {
                    format!("Export {}", prompt.print_format.name())
                } else {
                    prompt.action.title().into()
                };
                let submit = ui.add_enabled(allow, egui::Button::new(label));
                self.record("file submit", submit.rect);
                if let (true, Ok(destination)) = (submit.clicked(), destination) {
                    let result = match destination {
                        Destination::Printer(job) => self.submit_print(ctx, job, &prompt.print),
                        Destination::File(path) => self.perform_file(&prompt, &path),
                    };
                    match result {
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
    fn submit_print(
        &mut self,
        ctx: &egui::Context,
        job: PrinterJob,
        options: &Options,
    ) -> Result<(), String> {
        let mut document = Vec::new();
        print::write_postscript(
            self.editor.design(),
            self.print_title(),
            options.clone(),
            &mut document,
        )?;
        #[cfg(test)]
        let transport = self
            .print_transport
            .clone()
            .ok_or("Test print transport is missing")?;
        let queue = job.queue().to_owned();
        let (send, result) = mpsc::channel();
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("printer submission".into())
            .spawn(move || {
                #[cfg(not(test))]
                let outcome = job.submit(&document);
                #[cfg(test)]
                let outcome = transport(job, &document);
                let _ = send.send(outcome);
                ctx.request_repaint();
            })
            .map_err(|error| format!("Cannot start printer submission: {error}"))?;
        self.status = format!("Submitting PostScript to {queue}");
        self.pending_print = Some(PendingPrint { queue, result });
        Ok(())
    }

    pub(super) fn poll_print(&mut self) {
        let Some(pending) = &self.pending_print else {
            return;
        };
        let queue = &pending.queue;
        self.status = match pending.result.try_recv() {
            Ok(Ok(())) => format!("PostScript submitted to {queue}"),
            Ok(Err(error)) => format!("Print submission to {queue} failed: {error}"),
            Err(mpsc::TryRecvError::Disconnected) => {
                format!("Print submission status unavailable for {queue}")
            }
            Err(mpsc::TryRecvError::Empty) => return,
        };
        self.pending_print = None;
    }

    fn print_title(&self) -> &str {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .unwrap_or("QCA design")
    }

    fn perform_file(&mut self, prompt: &FilePrompt, path: &Path) -> Result<(), String> {
        let overwrite = prompt.confirmed;
        match prompt.action {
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
                let title = self.print_title();
                let mut bytes = Vec::new();
                let options = prompt.print.clone();
                let design = self.editor.design();
                match prompt.print_format {
                    PrintFormat::Html => print::write_html(design, title, options, &mut bytes)?,
                    PrintFormat::PostScript => {
                        print::write_postscript(design, title, options, &mut bytes)?
                    }
                }
                use std::io::Write;
                export_file(path, overwrite)?
                    .write_all(&bytes)
                    .map_err(|e| e.to_string())?;
                self.status = format!(
                    "Exported {} to {}",
                    prompt.print_format.name(),
                    path.display()
                );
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
                if prompt.action == FileAction::OpenVectors {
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

fn length_input(mm: &mut f64, unit: InputUnit, speed_mm: f64) -> egui::DragValue<'_> {
    let factor = unit.mm_per_unit();
    egui::DragValue::from_get_set(move |value| {
        if let Some(value) = value {
            *mm = value * factor;
        }
        *mm / factor
    })
    .speed(speed_mm / factor)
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
