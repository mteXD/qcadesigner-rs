use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use qcadesigner_rs::{
    coherence::{self, Dynamics},
    editor::{Editor, Grid, Identity, Tool},
    legacy::{CellEdit, Design, Function, NewCell, VectorTable},
    sim::{self, Config, Inputs, Simulation},
};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc,
    },
    thread,
};
#[path = "gui/annotations.rs"]
mod annotations;
#[path = "gui/dynamics.rs"]
mod dynamics;
#[path = "gui/files.rs"]
mod files;
use files::FileAction;
#[path = "gui/presentation.rs"]
mod presentation;
#[cfg(test)]
#[path = "gui/tests.rs"]
mod tests;
#[path = "gui/viewport.rs"]
mod viewport;
#[path = "gui/workflows.rs"]
mod workflows;
use viewport::Camera;

#[derive(Debug, Clone, PartialEq)]
struct RunKey {
    dynamic: Option<Dynamics>,
    vector: Option<(String, usize)>,
    document: Identity,
    settings: Vec<u64>,
    engine: usize,
    generation: u64,
}
struct Job {
    key: RunKey,
    rx: mpsc::Receiver<Result<Simulation, String>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Action {
    #[default]
    Select,
    Add,
}
impl Action {
    fn tool(self) -> Tool {
        match self {
            Self::Add => Tool::Place,
            Self::Select => Tool::Select,
        }
    }
}
struct CellDraft {
    clock: usize,
    function: Function,
    label: String,
    polarization: f64,
    set_polarization: bool,
}

impl Default for CellDraft {
    fn default() -> Self {
        Self {
            clock: 0,
            function: Function::Normal,
            label: String::new(),
            polarization: 0.,
            set_polarization: false,
        }
    }
}

impl CellDraft {
    fn placement_properties(&self) -> CellEdit {
        CellEdit {
            clock: Some(self.clock),
            function: Some(self.function),
            label: Some(self.label.clone()),
            polarization: self.set_polarization.then_some(self.polarization),
        }
    }
}

struct App {
    drawing: annotations::Drawing,
    file_prompt: Option<files::FilePrompt>,
    pending_print: Option<files::PendingPrint>,
    #[cfg(test)]
    print_transport: Option<files::PrintTransport>,
    allow_close: bool,
    clip: Option<qcadesigner_rs::legacy::Clipboard>,
    group_name: String,
    graph: Option<qcadesigner_rs::graph::Graph>,
    cursor: usize,
    graph_zoom: usize,
    bus_threshold: f64,
    dynamic: [Dynamics; 2],
    use_vectors: bool,
    vector_text: String,
    vector_cycles: usize,
    graph_sample: usize,
    show_trace_charge: bool,
    editor: Editor,
    path: Option<PathBuf>,
    camera: Camera,
    fit: bool,
    config: Config,
    engine: usize,
    status: String,
    dx: f64,
    dy: f64,
    action: Action,
    layer: usize,
    grids: Vec<Grid>,
    grid_index: usize,
    placement: CellDraft,
    selection_properties: CellDraft,
    show_layers: Vec<bool>,
    job: Option<Job>,
    result: Option<Simulation>,
    result_key: Option<RunKey>,
    generation: u64,
    pan_previous: Option<Pos2>,
    drag_origin: Option<Pos2>,
    box_origin: Option<(Pos2, bool)>,
    paint_stroke: Option<viewport::PaintStroke>,
    previous_primary_empty: Option<bool>,
    #[cfg(test)]
    layout: std::collections::BTreeMap<&'static str, Rect>,
}
impl Default for App {
    fn default() -> Self {
        Self {
            clip: None,
            drawing: Default::default(),
            file_prompt: None,
            pending_print: None,
            #[cfg(test)]
            print_transport: None,
            allow_close: false,
            group_name: String::new(),
            graph: None,
            cursor: 0,
            graph_zoom: 1,
            bus_threshold: 0.5,
            dynamic: [Dynamics::new(false), Dynamics::new(true)],
            use_vectors: false,
            vector_text: String::new(),
            vector_cycles: 1,
            graph_sample: 0,
            show_trace_charge: false,
            editor: Editor::new(Design::empty()),
            path: None,
            camera: Camera::default(),
            fit: false,
            config: Config::default(),
            engine: 0,
            status: "New empty document".into(),
            dx: 0.,
            dy: 0.,
            action: Action::Select,
            layer: 0,
            grids: vec![Grid::new(0., 0., 20.).unwrap()],
            grid_index: 0,
            placement: CellDraft::default(),
            selection_properties: CellDraft::default(),
            show_layers: vec![true],
            job: None,
            result: None,
            result_key: None,
            generation: 0,
            pan_previous: None,
            drag_origin: None,
            box_origin: None,
            paint_stroke: None,
            previous_primary_empty: None,
            #[cfg(test)]
            layout: Default::default(),
        }
    }
}
impl App {
    fn record(&mut self, name: &'static str, rect: Rect) {
        #[cfg(test)]
        self.layout.insert(name, rect);
        #[cfg(not(test))]
        let _ = (name, rect);
    }
    fn selected(&self) -> Option<usize> {
        self.editor.selection().iter().next().copied()
    }
    fn grid(&self) -> Grid {
        self.grids[self.grid_index]
    }
    fn run_key(&self) -> RunKey {
        let c = &self.config;
        RunKey {
            document: self.editor.identity(),
            dynamic: self.engine.checked_sub(1).map(|i| self.dynamic[i]),
            vector: self
                .use_vectors
                .then(|| (self.vector_text.clone(), self.vector_cycles)),
            engine: self.engine,
            generation: self.generation,
            settings: vec![
                c.samples as u64,
                c.tolerance.to_bits(),
                c.radius.to_bits(),
                c.epsilon_r.to_bits(),
                c.clock_high.to_bits(),
                c.clock_low.to_bits(),
                c.clock_shift.to_bits(),
                c.amplitude.to_bits(),
                c.max_iterations as u64,
                c.layer_separation.to_bits(),
                c.randomize as u64,
                c.seed,
                c.legacy_convergence as u64,
            ],
        }
    }
    fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.result = None;
        self.result_key = None;
    }
    fn invalidate_stale(&mut self) {
        let key = self.run_key();
        if self.job.as_ref().is_some_and(|j| j.key != key)
            || self.result_key.as_ref().is_some_and(|k| *k != key)
        {
            self.cancel();
            self.status = "Document/settings changed; simulation invalidated".into();
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        self.invalidate_stale();
        let Some(job) = &self.job else { return };
        if job.cancel.load(Ordering::Relaxed) {
            self.cancel();
            return;
        }
        match job.rx.try_recv() {
            Ok(result) => {
                let job = self.job.take().unwrap();
                if job.key != self.run_key() || job.cancel.load(Ordering::Relaxed) {
                    return;
                }
                match result {
                    Ok(s) => {
                        self.status =
                            format!("{} samples, {} unconverged", s.samples, s.unconverged);
                        self.result_key = Some(job.key);
                        self.result = Some(s);
                    }
                    Err(e) => self.status = e,
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.status = "Simulation worker stopped unexpectedly".into();
                self.job = None;
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(50))
            }
        }
    }
    fn replace_document(&mut self, design: Design, path: Option<PathBuf>) {
        let grids = match Grid::from_design(&design) {
            Ok(grids) if !grids.is_empty() => grids,
            Ok(_) => vec![Grid::new(0., 0., 20.).unwrap()],
            Err(e) => {
                self.status = format!("Invalid substrate grid: {e}");
                return;
            }
        };
        self.cancel();
        self.show_layers = design.layers.iter().map(|l| l.status != 2).collect();
        self.grids = grids;
        self.grid_index = 0;
        self.layer = design.cells.first().map_or(0, |c| c.layer);
        self.vector_text = format!(
            "%%VECTOR TABLE%%\n{}\n{}\n",
            "1".repeat(design.io(Function::Input).len()),
            "0".repeat(design.io(Function::Input).len())
        );
        self.use_vectors = false;
        self.editor = Editor::new(design);
        self.drawing.selected = None;
        self.drawing.picking = false;
        self.drawing.first_corner = None;
        self.path = path;
        self.action = Action::Select;
        self.previous_primary_empty = None;
        self.drag_origin = None;
        self.box_origin = None;
        self.paint_stroke = None;
        self.pan_previous = None;
        self.camera = Camera::default();
        self.fit = !self.editor.design().cells.is_empty()
            || !self.editor.design().annotations().is_empty();
        self.status = format!("Loaded {} cells", self.editor.design().cells.len());
    }
    fn load(&mut self, p: PathBuf) {
        match Design::load(&p) {
            Ok(d) => self.replace_document(d, Some(p)),
            Err(e) => self.status = e,
        }
    }
    fn new_document(&mut self) {
        if self.editor.is_dirty() {
            self.prompt_file(FileAction::New);
        } else {
            self.replace_document(Design::empty(), None);
        }
    }
    fn open(&mut self) {
        self.prompt_file(FileAction::Open);
    }
    fn save(&mut self) {
        if let Some(path) = self.path.clone() {
            self.save_to(path);
        } else {
            self.save_as();
        }
    }
    fn save_to(&mut self, path: PathBuf) {
        match self.editor.save(&path) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.path = Some(path);
            }
            Err(e) => self.status = e,
        }
    }
    fn save_as(&mut self) {
        self.prompt_file(FileAction::SaveAs);
    }
    fn set_action(&mut self, action: Action) {
        self.editor.set_tool(action.tool());
        self.action = action;
        self.previous_primary_empty = None;
        self.drag_origin = None;
        self.box_origin = None;
        self.paint_stroke = None;
    }
    fn read_properties(&mut self) {
        if let Some(c) = self
            .selected()
            .and_then(|id| self.editor.design().cell(id).ok())
        {
            self.selection_properties = CellDraft {
                clock: c.clock,
                function: c.function,
                label: c.label.clone(),
                polarization: (c.dots[0].charge - c.dots[1].charge) / 1.602_176_462e-19,
                set_polarization: false,
            };
        }
    }
    fn cell_properties_panel(&mut self, ui: &mut egui::Ui, has_selection: bool) {
        let mut draft = if has_selection {
            std::mem::take(&mut self.selection_properties)
        } else {
            std::mem::take(&mut self.placement)
        };
        let mut edit = CellEdit::default();
        let role_picker = egui::ComboBox::from_label("Role")
            .selected_text(format!("{:?}", draft.function))
            .show_ui(ui, |ui| {
                for role in [
                    Function::Normal,
                    Function::Input,
                    Function::Output,
                    Function::Fixed,
                ] {
                    let response =
                        ui.selectable_value(&mut draft.function, role, format!("{role:?}"));
                    if role == Function::Fixed {
                        self.record("role fixed", response.rect);
                    }
                    if response.clicked() {
                        edit.function = Some(role);
                    }
                }
            });
        self.record("role", role_picker.response.rect);
        if edit.function.is_some_and(|role| role != Function::Fixed) {
            draft.set_polarization = false;
        }
        ui.horizontal(|ui| {
            ui.label("Phase");
            let phase = ui.add(egui::DragValue::new(&mut draft.clock).range(0..=3));
            self.record(
                if has_selection {
                    "phase"
                } else {
                    "new cell phase"
                },
                phase.rect,
            );
            if phase.changed() {
                edit.clock = Some(draft.clock);
            }
        });
        let label = ui.add(
            egui::TextEdit::singleline(&mut draft.label).id(egui::Id::new(if has_selection {
                "cell_label"
            } else {
                "placement_label"
            })),
        );
        self.record(
            if has_selection {
                "label"
            } else {
                "new cell label"
            },
            label.rect,
        );
        if label.changed() {
            edit.label = Some(draft.label.clone());
        }
        let fixed = if has_selection {
            self.editor.selection().iter().all(|id| {
                self.editor
                    .design()
                    .cell(*id)
                    .is_ok_and(|cell| edit.function.unwrap_or(cell.function) == Function::Fixed)
            })
        } else {
            draft.function == Function::Fixed
        };
        if !has_selection {
            ui.add_enabled(
                fixed,
                egui::Checkbox::new(&mut draft.set_polarization, "Set serialized polarization"),
            );
        }
        let polarization = ui.add_enabled(
            fixed && (has_selection || draft.set_polarization),
            egui::DragValue::new(&mut draft.polarization)
                .range(-1.0..=1.0)
                .clamp_existing_to_range(false)
                .speed(0.01)
                .prefix("Polarization "),
        );
        self.record("polarization", polarization.rect);
        if polarization.changed() && fixed {
            edit.polarization = Some(draft.polarization);
            draft.set_polarization = true;
        }
        ui.label("Dots show saved charge, not a simulated state.");
        if has_selection {
            self.selection_properties = draft;
        } else {
            self.placement = draft;
        }
        if has_selection
            && (edit.function.is_some()
                || edit.clock.is_some()
                || edit.label.is_some()
                || edit.polarization.is_some())
        {
            let result = self.editor.edit_selection(edit);
            if result.is_err() {
                self.read_properties();
            }
            self.command_result(result);
        }
    }
    fn command_result(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => self.status = "Edit applied".into(),
            Err(e) => self.status = e,
        }
        self.invalidate_stale();
    }
    fn add_at(&mut self, x: f64, y: f64) {
        let r = self.grid().snap(x, y).and_then(|(x, y)| {
            let mut cell = NewCell::at(self.layer, x, y);
            cell.properties = self.placement.placement_properties();
            let id = self.editor.add_cell(cell)?;
            self.editor.select([id])
        });
        if r.is_ok() {
            self.read_properties();
        }
        self.command_result(r);
    }
    fn move_selected(&mut self) {
        let Some(c) = self
            .selected()
            .and_then(|id| self.editor.design().cell(id).ok())
        else {
            return;
        };
        let (cx, cy) = (c.x, c.y);
        let r = self
            .grid()
            .snap(cx + self.dx, cy + self.dy)
            .and_then(|(x, y)| self.editor.translate_selection(x - cx, y - cy));
        self.command_result(r);
    }
    fn delete_selected(&mut self) {
        let r = self.editor.delete_selection();
        self.command_result(r);
    }
    fn refresh_grids(&mut self) {
        match Grid::from_design(self.editor.design()) {
            Ok(mut grids) => {
                if grids.is_empty() {
                    grids.push(Grid::new(0., 0., 20.).expect("valid fallback grid"));
                }
                self.grid_index = self.grid_index.min(grids.len() - 1);
                self.grids = grids;
            }
            Err(e) => self.status = format!("Invalid substrate grid: {e}"),
        }
    }
    fn undo(&mut self) {
        if self.editor.undo() {
            self.read_properties();
        }
        self.sync_layers();
        self.refresh_grids();
        self.drawing.selected = None;
        self.drag_origin = None;
        self.box_origin = None;
        self.paint_stroke = None;
        self.invalidate_stale();
    }
    fn redo(&mut self) {
        if self.editor.redo() {
            self.read_properties();
        }
        self.sync_layers();
        self.refresh_grids();
        self.drawing.selected = None;
        self.drag_origin = None;
        self.box_origin = None;
        self.paint_stroke = None;
        self.invalidate_stale();
    }
    fn history_shortcut(&mut self, ctx: &egui::Context) {
        if self.file_prompt.is_some() || ctx.wants_keyboard_input() {
            return;
        }
        let redo = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if (modifiers.ctrl || modifiers.mac_cmd) && !modifiers.alt => match key {
                    egui::Key::Z => Some(modifiers.shift),
                    egui::Key::Y if !modifiers.shift => Some(true),
                    _ => None,
                },
                _ => None,
            })
        });
        match redo {
            Some(false) if self.editor.can_undo() => self.undo(),
            Some(true) if self.editor.can_redo() => self.redo(),
            _ => {}
        }
    }
    fn start(&mut self) {
        if self.job.is_some() || self.editor.is_dragging() {
            return;
        }
        let (d, inputs) = if self.use_vectors {
            let design = self.editor.design();
            match VectorTable::parse(&self.vector_text, design.io(Function::Input).len()).and_then(
                |t| {
                    t.prepare(
                        design,
                        if self.engine == 2 {
                            1
                        } else {
                            self.vector_cycles
                        },
                    )
                },
            ) {
                Ok(run) => run,
                Err(e) => {
                    self.status = e;
                    return;
                }
            }
        } else {
            (self.editor.design().clone(), Inputs::Exhaustive)
        };
        let dynamic = self.engine.checked_sub(1).map(|i| self.dynamic[i]);
        let c = self.config.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0));
        let ca = cancel.clone();
        let pr = progress.clone();
        thread::spawn(move || {
            let report = |p: f32| pr.store(p.to_bits(), Ordering::Relaxed);
            let r = match dynamic {
                Some(opt) => coherence::simulate(&d, &c, &opt, &inputs, Some(&ca), report),
                None => sim::simulate(&d, &c, &inputs, Some(&ca), report),
            };
            let _ = tx.send(r);
        });
        self.job = Some(Job {
            key: self.run_key(),
            rx,
            cancel,
            progress,
        });
        self.result = None;
        self.result_key = None;
        self.status = "Simulation running".into();
    }
    fn ui(&mut self, ctx: &egui::Context) {
        // egui 0.31.1 calls gui_zoom at end_pass; disable it before that hook.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        self.poll(ctx);
        self.poll_print();
        self.history_shortcut(ctx);
        self.graph_window(ctx);
        self.drawing_window(ctx);
        let busy = self.job.is_some();
        let menu = egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                let file = ui.menu_button("File", |ui| {
                    let new = ui.button("New");
                    self.record("New", new.rect);
                    if new.clicked() {
                        self.new_document();
                        ui.close_menu();
                    }
                    if ui.button("Open…").clicked() {
                        self.open();
                        ui.close_menu();
                    }
                    if ui.button("Save").clicked() {
                        self.save();
                        ui.close_menu();
                    }
                    if ui.button("Print-ready page…").clicked() {
                        self.prompt_file(FileAction::Print);
                        ui.close_menu();
                    }
                    if ui.button("Save as…").clicked() {
                        self.save_as();
                        ui.close_menu();
                    }
                });
                self.record("File", file.response.rect);
                ui.menu_button("Edit", |ui| {
                    ui.add_enabled_ui(!busy, |ui| self.edit_menu(ui))
                });
                if ui.button("Drawing").clicked() {
                    self.drawing.open = true;
                }
                ui.menu_button("Graph", |ui| self.graph_menu(ui));
                let view = ui.menu_button("View", |ui| {
                    let zoom = ui.button("Zoom in");
                    self.record("Zoom in", zoom.rect);
                    if zoom.clicked() {
                        self.camera.zoom = (self.camera.zoom * 1.2).min(100.);
                    }
                    if ui.button("Zoom out").clicked() {
                        self.camera.zoom = (self.camera.zoom / 1.2).max(0.02);
                    }
                    if ui.button("Reset zoom").clicked() {
                        self.camera.zoom = 2.;
                    }
                    if ui.button("Fit circuit").clicked() {
                        self.fit = true;
                        ui.close_menu();
                    }
                    if ui.button("Fit selection").clicked() {
                        if let Some(r) =
                            ctx.memory(|m| m.data.get_temp::<Rect>(egui::Id::new("viewport_rect")))
                        {
                            self.fit_view(r, true);
                        }
                        ui.close_menu();
                    }
                });
                self.record("View", view.response.rect);
                if ui
                    .add_enabled(self.editor.can_undo(), egui::Button::new("Undo"))
                    .on_hover_text("Ctrl+Z")
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(self.editor.can_redo(), egui::Button::new("Redo"))
                    .on_hover_text("Ctrl+Shift+Z or Ctrl+Y")
                    .clicked()
                {
                    self.redo();
                }
                ui.label("Ctrl +/- · Ctrl wheel · Space drag · Arrows");
            });
        });
        self.record("menu", menu.response.rect);
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if self.editor.is_dirty() {
                    ui.label("Unsaved changes");
                }
                if let Some(j) = &self.job {
                    ui.add(
                        egui::ProgressBar::new(f32::from_bits(j.progress.load(Ordering::Relaxed)))
                            .show_percentage(),
                    );
                    if ui.button("Cancel").clicked() {
                        self.cancel();
                        self.status = "Simulation cancelled".into();
                    }
                }
            });
        });
        let ribbon = egui::SidePanel::left("ribbon")
            .exact_width(92.)
            .resizable(false)
            .show(ctx, |ui| {
                for (action, label) in [(Action::Select, "Select"), (Action::Add, "Add")] {
                    let r = ui.selectable_label(self.action == action, label);
                    let r = if action == Action::Select {
                        r.on_hover_text("Drag empty space to box select; drag a cell to move")
                    } else {
                        r.on_hover_text("Click or drag to add cells along the snap grid")
                    };
                    self.record(label, r.rect);
                    if r.clicked() {
                        self.set_action(action);
                    }
                }
            });
        self.record("ribbon", ribbon.response.rect);
        let mut export_diagnostic = false;
        let panel = egui::SidePanel::right("properties")
            .default_width(310.)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Circuit");
                    ui.label(format!("{} cells", self.editor.design().cells.len()));
                    for (i, l) in self.editor.design().layers.iter().enumerate() {
                        ui.checkbox(&mut self.show_layers[i], &l.name);
                    }
                    egui::ComboBox::from_label("Cell layer")
                        .selected_text(self.layer.to_string())
                        .show_ui(ui, |ui| {
                            for (i, l) in self.editor.design().layers.iter().enumerate() {
                                ui.selectable_value(&mut self.layer, i, &l.name);
                            }
                        });
                    egui::ComboBox::from_label("Snap grid")
                        .selected_text(format!("{} nm", self.grid().spacing))
                        .show_ui(ui, |ui| {
                            for (i, g) in self.grids.iter().enumerate() {
                                ui.selectable_value(
                                    &mut self.grid_index,
                                    i,
                                    format!(
                                        "{}: ({}, {}) / {} nm",
                                        i, g.origin_x, g.origin_y, g.spacing
                                    ),
                                );
                            }
                        });
                    if self.grids.len() == 1 {
                        ui.label("Snap uses substrate origin/spacing; empty documents use 20 nm.");
                    }
                    if let Some(c) = self
                        .selected()
                        .and_then(|id| self.editor.design().cell(id).ok())
                    {
                        ui.separator();
                        ui.label(format!(
                            "{} · {:?} · phase {}",
                            c.identifier(),
                            c.function,
                            c.clock
                        ));
                        ui.label(format!("({:.3}, {:.3}) nm", c.x, c.y));
                        ui.horizontal(|ui| {
                            ui.label("Δx");
                            ui.add(egui::DragValue::new(&mut self.dx).speed(0.1));
                            ui.label("Δy");
                            ui.add(egui::DragValue::new(&mut self.dy).speed(0.1));
                        });
                        if ui.button("Move selected (snapped nm)").clicked() {
                            self.move_selected();
                        }
                        if ui.button("Delete selection").clicked() {
                            self.delete_selected();
                        }
                    }
                    if self.selected().is_some() {
                        ui.separator();
                        ui.heading("Edit selection");
                        ui.push_id("selected_properties", |ui| {
                            ui.add_enabled_ui(!busy && !self.editor.is_dragging(), |ui| {
                                self.cell_properties_panel(ui, true);
                            });
                        });
                    }
                    if self.action == Action::Add {
                        ui.separator();
                        ui.heading("New cell properties");
                        ui.push_id("placement_properties", |ui| {
                            self.cell_properties_panel(ui, false)
                        });
                    }
                    ui.separator();
                    let heading = ui.heading("Simulation");
                    self.record("Simulation heading", heading.rect);
                    ui.add_enabled_ui(!busy, |ui| {
                        let previous_engine = self.engine;
                        egui::ComboBox::from_label("Engine")
                            .selected_text(
                                [
                                    "Bistable approximation",
                                    "Coherence vector",
                                    "Energy dissipation",
                                ][self.engine],
                            )
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.engine, 0, "Bistable approximation");
                                ui.selectable_value(&mut self.engine, 1, "Coherence vector");
                                ui.selectable_value(
                                    &mut self.engine,
                                    2,
                                    "Coherence vector + energy",
                                );
                            });
                        if previous_engine != self.engine
                            && (self.config.radius == 65. || self.config.radius == 80.)
                        {
                            self.config.radius = if self.engine == 0 { 65. } else { 80. };
                        }
                        ui.collapsing("Input vectors", |ui| self.vector_controls(ui));
                        if self.engine != 0 {
                            self.dynamic_controls(ui);
                        } else {
                            ui.horizontal(|ui| {
                                ui.label("Samples");
                                ui.add(
                                    egui::DragValue::new(&mut self.config.samples)
                                        .range(4..=10_000_000),
                                );
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.label("Radius (nm)");
                            ui.add(egui::DragValue::new(&mut self.config.radius).speed(0.5_f32));
                        });
                        ui.collapsing("Advanced parameters", |ui| {
                            macro_rules! f {
                                ($label:expr,$field:ident,$speed:expr) => {
                                    ui.horizontal(|ui| {
                                        ui.label($label);
                                        ui.add(
                                            egui::DragValue::new(&mut self.config.$field)
                                                .speed($speed),
                                        );
                                    });
                                };
                            }
                            f!("Tolerance", tolerance, 0.0001_f32);
                            f!("Relative permittivity", epsilon_r, 0.1_f32);
                            f!("Clock high (J)", clock_high, 1e-23);
                            f!("Clock low (J)", clock_low, 1e-24);
                            f!("Clock shift (J)", clock_shift, 1e-24);
                            f!("Amplitude factor", amplitude, 0.1_f32);
                            f!("Layer separation (nm)", layer_separation, 0.1_f32);
                            ui.horizontal(|ui| {
                                ui.label("Max iterations");
                                ui.add(egui::DragValue::new(&mut self.config.max_iterations));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Seed");
                                ui.add(egui::DragValue::new(&mut self.config.seed));
                            });
                            ui.checkbox(&mut self.config.randomize, "Randomize order");
                            ui.checkbox(
                                &mut self.config.legacy_convergence,
                                "Legacy convergence behavior",
                            );
                            if ui.button("Reset defaults").clicked() {
                                self.config = Config::default();
                            }
                        });
                        if ui
                            .add_enabled(
                                !self.editor.design().cells.is_empty(),
                                egui::Button::new("Run simulation"),
                            )
                            .clicked()
                        {
                            self.start();
                        }
                    });
                    if let Some(s) = &self.result {
                        ui.separator();
                        ui.heading("Results");
                        ui.label(format!(
                            "{} samples · {} unconverged",
                            s.samples, s.unconverged
                        ));
                        if ui.button("Export CSV…").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .set_file_name("traces.csv")
                                .save_file()
                            {
                                match std::fs::File::create(p)
                                    .map_err(|e| e.to_string())
                                    .and_then(|f| s.write_csv(std::io::BufWriter::new(f)))
                                {
                                    Ok(()) => self.status = "Exported traces".into(),
                                    Err(e) => self.status = e,
                                }
                            }
                        }
                        if let Some(info) = &s.dynamics {
                            if let Some(trace) = &info.diagnostic {
                                ui.label(format!(
                                    "c{:04} · {} diagnostic rows",
                                    trace.cell,
                                    trace.rows.len()
                                ));
                                if ui.button("Export selected-cell trace…").clicked() {
                                    export_diagnostic = true;
                                }
                            }

                            ui.label(format!(
                                "{} integration steps · {:.5} fs per recorded sample",
                                info.steps,
                                info.dt * info.stride as f64 * 1e15
                            ));
                            if let Some(cycles) = &info.cycles {
                                ui.label(format!(
                                    "{} complete cycles · bath {:.6e} eV",
                                    cycles.len(),
                                    cycles.iter().map(|e| e.bath).sum::<f64>() / 1.602176462e-19
                                ));
                                for (label, name, per_cell) in [
                                    ("Export energy…", "energy.csv", false),
                                    ("Export per-cell energy…", "cell-energy.csv", true),
                                ] {
                                    if ui.button(label).clicked() {
                                        if let Some(p) =
                                            rfd::FileDialog::new().set_file_name(name).save_file()
                                        {
                                            let result = std::fs::File::create(p)
                                                .map_err(|e| e.to_string())
                                                .and_then(|f| {
                                                    let writer = std::io::BufWriter::new(f);
                                                    if per_cell {
                                                        info.write_cell_energy(writer)
                                                    } else {
                                                        info.write_energy(writer)
                                                    }
                                                });
                                            match result {
                                                Ok(()) => self.status = format!("Exported {name}"),
                                                Err(e) => self.status = e,
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        self.graph_sample = self.graph_sample.min(s.samples - 1);
                        ui.add(
                            egui::Slider::new(&mut self.graph_sample, 0..=s.samples - 1)
                                .text("Sample"),
                        );
                        ui.collapsing("Clocks (J)", |ui| {
                            for (k, clock) in s.clocks.iter().enumerate() {
                                ui.label(format!("Clock {k}: {:.6e} J", clock[self.graph_sample]));
                            }
                        });
                        ui.checkbox(
                            &mut self.show_trace_charge,
                            "Show I/O charge at selected sample",
                        );
                        for t in &s.traces {
                            ui.label(format!(
                                "c{:04} {}  {:.4}",
                                t.id, t.label, t.values[self.graph_sample]
                            ));
                            let (rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 70.),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 0., Color32::from_gray(22));
                            let n = t.values.len();
                            let stride = (n / 1000).max(1);
                            let points: Vec<_> = (0..n)
                                .step_by(stride)
                                .map(|i| {
                                    Pos2::new(
                                        rect.left()
                                            + i as f32 / (n - 1).max(1) as f32 * rect.width(),
                                        rect.center().y
                                            - t.values[i] as f32 * rect.height() * 0.45_f32,
                                    )
                                })
                                .collect();
                            painter.add(egui::Shape::line(
                                points,
                                Stroke::new(1.2_f32, Color32::LIGHT_GREEN),
                            ));
                        }
                    }
                });
            });
        self.record("simulation", panel.response.rect);
        if export_diagnostic {
            self.prompt_file(FileAction::Diagnostic);
        }
        let canvas = egui::CentralPanel::default().show(ctx, |ui| self.viewport(ui));
        ctx.memory_mut(|m| {
            m.data
                .insert_temp(egui::Id::new("viewport_rect"), canvas.response.rect)
        });
        self.invalidate_stale();
        if ctx.input(|i| i.viewport().close_requested())
            && self.editor.is_dirty()
            && !self.allow_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.prompt_file(FileAction::Close);
        }
        self.file_dialog(ctx);
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.ui(ctx);
    }
}
fn main() -> eframe::Result<()> {
    let mut app = App::default();
    let mut args = std::env::args_os().skip(1);
    if let Some(path) = args.next() {
        if path == "--graph" {
            if let Some(path) = args.next() {
                if let Err(e) = app.load_graph(&PathBuf::from(path)) {
                    app.status = e;
                }
            } else {
                app.status = "Missing --graph path".into();
            }
        } else {
            app.load(PathBuf::from(path));
        }
    }
    eframe::run_native(
        "QCADesigner-RS (alpha)",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1200., 800.]),
            ..Default::default()
        },
        Box::new(move |_| Ok(Box::new(app))),
    )
}
