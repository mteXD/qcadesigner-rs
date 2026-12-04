use super::*;
use eframe::egui::{Key, PointerButton};

fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>, ctrl: bool) {
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
            modifiers: egui::Modifiers {
                ctrl,
                ..Default::default()
            },
            events,
            ..Default::default()
        },
        |ctx| app.ui(ctx),
    );
}
fn key(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            ctrl: true,
            ..Default::default()
        },
    }
}
fn click(app: &mut App, ctx: &egui::Context, pos: Pos2) {
    frame(
        app,
        ctx,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
        false,
    );
    frame(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
        false,
    );
    // Floating menus settle their measured/constrained bounds on the next frame.
    frame(app, ctx, vec![], false);
}
#[test]
fn keyboard_history_works_and_respects_text_focus_and_file_dialogs() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let add = app.layout["Add"].center();
    click(&mut app, &ctx, add);
    let viewport = app.layout["viewport"].center();
    click(&mut app, &ctx, viewport);
    assert_eq!(app.editor.design().cells.len(), 1);
    let chord = |key, shift| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            ctrl: true,
            command: true,
            shift,
            ..Default::default()
        },
    };
    frame(&mut app, &ctx, vec![chord(Key::Z, false)], true);
    assert!(app.editor.design().cells.is_empty());
    frame(&mut app, &ctx, vec![chord(Key::Z, true)], true);
    assert_eq!(app.editor.design().cells.len(), 1);
    frame(&mut app, &ctx, vec![chord(Key::Z, false)], true);
    frame(&mut app, &ctx, vec![chord(Key::Y, false)], true);
    assert_eq!(app.editor.design().cells.len(), 1);

    let field = app.layout["label"].center();
    click(&mut app, &ctx, field);
    assert!(ctx.wants_keyboard_input());
    frame(&mut app, &ctx, vec![chord(Key::Z, false)], true);
    assert_eq!(app.editor.design().cells.len(), 1);

    ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new("cell_label")));
    app.prompt_file(FileAction::Open);
    frame(&mut app, &ctx, vec![chord(Key::Z, false)], true);
    assert_eq!(app.editor.design().cells.len(), 1);
}

#[test]
fn keyboard_zoom_is_camera_only_and_scoped() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let layout = app.layout.clone();
    let font = ctx.style().text_styles.clone();
    let pos = layout["viewport"].center();
    let zoom = app.camera.zoom;
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(pos), key(Key::Plus)],
        true,
    );
    frame(&mut app, &ctx, vec![], false);
    assert!(app.camera.zoom > zoom);
    assert_eq!(ctx.zoom_factor(), 1.);
    assert_eq!(ctx.style().text_styles, font);
    for name in ["ribbon", "simulation", "menu"] {
        assert_eq!(app.layout[name], layout[name]);
    }
    let zoom = app.camera.zoom;
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(Pos2::new(1100., 100.)),
            key(Key::Minus),
        ],
        true,
    );
    assert_eq!(app.camera.zoom, zoom);
    app.set_action(Action::Add);
    frame(&mut app, &ctx, vec![], false);
    let label = app.layout["new cell label"].center();
    click(&mut app, &ctx, label);
    assert!(ctx.wants_keyboard_input());
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(pos), key(Key::Minus)],
        true,
    );
    assert_eq!(app.camera.zoom, zoom);
}

#[test]
fn minus_reset_and_transforms_do_not_resize_ui() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let pos = app.layout["viewport"].center();
    let layout = app.layout.clone();
    for (key_code, expected) in [(Key::Minus, 2. / 1.2), (Key::Num0, 2.)] {
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pos), key(key_code)],
            true,
        );
        frame(&mut app, &ctx, vec![], false);
        assert!((app.camera.zoom - expected).abs() < 1e-6);
        assert_eq!(ctx.zoom_factor(), 1.);
        for name in ["menu", "ribbon", "simulation"] {
            assert_eq!(layout[name], app.layout[name]);
        }
    }
    let rect = app.layout["viewport"];
    let anchor = rect.center() + Vec2::new(60., 35.);
    let world = app.camera.world(rect, anchor);
    app.camera.zoom_at(rect, anchor, 1.7);
    let actual = app.camera.world(rect, anchor);
    assert!((world.0 - actual.0).abs() < 1e-4 && (world.1 - actual.1).abs() < 1e-4);
    assert!((app.camera.screen(rect, world.0, world.1) - anchor).length() < 1e-4);
}

fn pointer(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}
#[test]
fn escape_cancels_preview_without_history_or_dirty_change() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_at(0., 0.);
    app.editor.mark_saved();
    app.set_action(Action::Select);
    frame(&mut app, &ctx, vec![], false);
    let pos = app.layout["viewport"].center();
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(pos), pointer(pos, true)],
        false,
    );
    let end = pos + Vec2::new(120., 40.);
    frame(&mut app, &ctx, vec![egui::Event::PointerMoved(end)], false);
    assert!(app.editor.is_dragging());
    assert!(app.editor.preview_design().cells[0].x > 0.);
    assert_eq!(app.editor.design().cells[0].x, 0.);
    frame(&mut app, &ctx, vec![key(Key::Escape)], false);
    frame(&mut app, &ctx, vec![pointer(end, false)], false);
    assert!(!app.editor.is_dragging());
    assert!(!app.editor.is_dirty());
    assert_eq!(app.editor.design().cells[0].x, 0.);
    app.undo();
    assert!(app.editor.design().cells.is_empty());
}

#[test]
fn snapped_properties_overlap_history_save_and_new_document() {
    let mut app = App::default();
    app.grids = vec![Grid::new(-3., 7., 20.).unwrap()];
    app.add_at(0., 0.);
    let id = app.selected().unwrap();
    assert_eq!(
        (
            app.editor.design().cells[0].x,
            app.editor.design().cells[0].y
        ),
        (-3., 7.)
    );
    let before = app.editor.identity();
    app.add_at(1., 1.);
    assert_eq!(app.editor.identity(), before);
    app.dx = 27.;
    app.dy = -11.;
    app.move_selected();
    let c = app.editor.design().cell(id).unwrap();
    assert_eq!((c.x, c.y), (17., -13.));
    app.editor
        .edit_selection(CellEdit {
            function: Some(Function::Fixed),
            clock: Some(3),
            label: Some("fixed +".into()),
            polarization: Some(0.5),
        })
        .unwrap();
    let c = app.editor.design().cell(id).unwrap();
    assert_eq!(
        (c.function, c.clock, c.label.as_str()),
        (Function::Fixed, 3, "fixed +")
    );
    let path = std::env::temp_dir().join(format!("qca-gui-save-{}.qca", std::process::id()));
    app.save_to(path.clone());
    assert!(!app.editor.is_dirty());
    app.dx = 20.;
    app.dy = 0.;
    app.move_selected();
    assert!(app.editor.is_dirty());
    app.undo();
    assert!(!app.editor.is_dirty());
    app.redo();
    assert!(app.editor.is_dirty());
    let saved = Design::load(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(saved.cells[0].label, "fixed +");
    app.replace_document(Design::empty(), None);
    assert!(app.editor.design().cells.is_empty());
    assert!(!app.editor.is_dirty() && !app.editor.can_undo() && app.editor.selection().is_empty());
    assert_eq!(app.editor.tool(), Tool::Select);
}

#[test]
fn selected_cell_properties_apply_live_without_replacing_other_fields() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    for (x, role, clock, label) in [
        (0., Function::Input, 0, "A"),
        (40., Function::Output, 1, "Y"),
    ] {
        app.placement.function = role;
        app.placement.clock = clock;
        app.placement.label = label.into();
        app.add_at(x, 0.);
    }
    app.editor.select([1, 2]).unwrap();
    app.read_properties();
    let unchanged = app.editor.identity();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    assert_eq!(app.editor.identity(), unchanged);

    set_file_dialog_text(&mut app, &ctx, "phase", "3".into());
    assert!(app.editor.design().cells.iter().all(|cell| cell.clock == 3));
    assert_eq!(
        app.editor.design().cell(1).unwrap().function,
        Function::Input
    );
    assert_eq!(
        app.editor.design().cell(2).unwrap().function,
        Function::Output
    );
    frame(&mut app, &ctx, vec![key(Key::Enter)], false);

    let role = app.layout["role"].center();
    click(&mut app, &ctx, role);
    let fixed = app.layout["role fixed"].center();
    click(&mut app, &ctx, fixed);
    assert!(app
        .editor
        .design()
        .cells
        .iter()
        .all(|cell| cell.function == Function::Fixed));

    set_file_dialog_text(&mut app, &ctx, "polarization", "0.5".into());
    let design = app.editor.design();
    for cell in &design.cells {
        let polarization = (cell.dots[0].charge - cell.dots[1].charge) / 1.602_176_462e-19;
        assert!((polarization - 0.5).abs() < 1e-12);
    }
    assert_eq!(design.cell(1).unwrap().label, "A");
    assert_eq!(design.cell(2).unwrap().label, "Y");
    frame(&mut app, &ctx, vec![key(Key::Enter)], false);
    set_file_dialog_text(&mut app, &ctx, "label", "fixed".into());
    assert!(ctx.wants_keyboard_input());
    assert!(app
        .editor
        .design()
        .cells
        .iter()
        .all(|cell| cell.label == "fixed" && cell.clock == 3));

    app.undo();
    assert_eq!(app.editor.design().cell(1).unwrap().label, "A");
    assert_eq!(app.editor.design().cell(2).unwrap().label, "Y");

    app.set_action(Action::Add);
    frame(&mut app, &ctx, vec![], false);
    set_file_dialog_text(&mut app, &ctx, "new cell phase", "2".into());
    assert!(app.editor.design().cells.iter().all(|cell| cell.clock == 3));
    app.add_at(80., 0.);
    assert_eq!(app.editor.design().cells.len(), 3);
    assert_eq!(app.editor.design().cell(3).unwrap().clock, 2);
}

fn completed_job(app: &mut App) -> Arc<AtomicBool> {
    let simulation = Simulation {
        dynamics: None,
        samples: 4,
        traces: vec![],
        clocks: std::array::from_fn(|_| vec![0.; 4]),
        unconverged: 0,
    };
    let (tx, rx) = mpsc::channel();
    tx.send(Ok(simulation)).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    app.job = Some(Job {
        key: app.run_key(),
        rx,
        cancel: cancel.clone(),
        progress: Arc::new(AtomicU32::new(0)),
    });
    cancel
}
#[test]
fn stale_document_config_engine_and_cancelled_completed_workers_are_rejected() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_at(0., 0.);
    completed_job(&mut app);
    app.poll(&ctx);
    assert!(app.result.is_some());
    app.config.seed += 1;
    app.invalidate_stale();
    assert!(app.result.is_none());
    let cancel = completed_job(&mut app);
    app.config.samples += 4;
    app.poll(&ctx);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(app.result.is_none() && app.job.is_none());
    let cancel = completed_job(&mut app);
    app.editor.translate_selection(20., 0.).unwrap();
    app.poll(&ctx);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(app.result.is_none());
    app.undo();
    app.poll(&ctx);
    assert!(app.result.is_none());
    let cancel = completed_job(&mut app);
    app.engine = 1;
    app.poll(&ctx);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(app.result.is_none());
    app.engine = 0;
    let cancel = completed_job(&mut app);
    app.cancel();
    app.poll(&ctx);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(app.result.is_none());
    let cancel = completed_job(&mut app);
    cancel.store(true, Ordering::Relaxed);
    app.poll(&ctx);
    assert!(app.result.is_none());
    let cancel = completed_job(&mut app);
    app.replace_document(Design::empty(), None);
    app.poll(&ctx);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(app.result.is_none());
}
#[test]
fn ribbon_add_select_drag_delete_and_panel_retention() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    assert!(app.editor.design().cells.is_empty());
    assert!(app.layout["ribbon"].right() < app.layout["simulation"].left());
    assert!(app.layout["menu"].bottom() <= app.layout["ribbon"].top());
    let button = app_layout_center("Add", &app);
    click(&mut app, &ctx, button);
    let pos = app.layout["viewport"].center();
    click(&mut app, &ctx, pos);
    assert_eq!(app.editor.design().cells.len(), 1);
    let id = app.editor.design().cells[0].id;
    let button = app_layout_center("Select", &app);
    click(&mut app, &ctx, button);
    let target = pos + Vec2::new(80., 0.);
    frame(
        &mut app,
        &ctx,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
        false,
    );
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(target)],
        false,
    );
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerButton {
            pos: target,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
        false,
    );
    assert!(app.editor.design().cell(id).unwrap().x > 0.);
    app.undo();
    assert_eq!(app.editor.design().cell(id).unwrap().x, 0.);
    click(&mut app, &ctx, pos);
    frame(&mut app, &ctx, vec![key(Key::Delete)], false);
    assert!(app.editor.design().cells.is_empty());
    assert!(app.layout.contains_key("simulation"));
}
fn app_layout_center(name: &str, app: &App) -> Pos2 {
    app.layout[name].center()
}

fn viewport_drag(app: &mut App, ctx: &egui::Context, start: Pos2, end: Pos2, shift: bool) {
    let modifiers = egui::Modifiers {
        shift,
        ..Default::default()
    };
    for (pos, pressed) in [(start, Some(true)), (end, None), (end, Some(false))] {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers,
            });
        }
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| app.ui(ctx),
        );
    }
}

#[test]
fn drag_add_fills_skipped_grid_sites_and_undoes_in_one_step() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_at(40., 0.);
    app.set_action(Action::Add);
    app.placement.clock = 2;
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let r = app.layout["viewport"];
    let start = app.camera.screen(r, 0., 0.);
    let end = app.camera.screen(r, 80., 0.);
    viewport_drag(&mut app, &ctx, start, end, false);
    let mut sites: Vec<_> = app
        .editor
        .design()
        .cells
        .iter()
        .map(|c| (c.x as i32, c.clock))
        .collect();
    sites.sort();
    assert_eq!(sites, [(0, 2), (20, 2), (40, 0), (60, 2), (80, 2)]);
    app.undo();
    assert_eq!(app.editor.design().cells.len(), 1);
    assert_eq!(app.editor.design().cells[0].x, 40.);
    app.redo();
    assert_eq!(app.editor.design().cells.len(), 5);
}

#[test]
fn box_select_and_context_delete_work_without_switching_tools() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    for x in [0., 40., 100.] {
        app.add_at(x, 0.);
    }
    let identity = app.editor.identity();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let r = app.layout["viewport"];
    let start = app.camera.screen(r, -15., -15.);
    let end = app.camera.screen(r, 55., 15.);
    viewport_drag(&mut app, &ctx, start, end, false);
    assert_eq!(
        app.editor.selection().iter().copied().collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(app.editor.identity(), identity);
    let start = app.camera.screen(r, 85., -15.);
    let end = app.camera.screen(r, 115., 15.);
    viewport_drag(&mut app, &ctx, start, end, true);
    assert_eq!(app.editor.selection().len(), 3);

    let pos = app.camera.screen(r, 40., 0.);
    for pressed in [true, false] {
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
            false,
        );
    }
    frame(&mut app, &ctx, vec![], false);
    let delete = app.layout["viewport context delete"].center();
    click(&mut app, &ctx, delete);
    assert!(app.editor.design().cells.is_empty());
    app.undo();
    assert_eq!(app.editor.design().cells.len(), 3);
}

#[test]
fn file_view_menus_and_selection_properties_keep_simulation_panel() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_at(0., 0.);
    app.editor.mark_saved();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let panel = app.layout["simulation"];
    assert_eq!(app.action, Action::Select);
    assert_eq!(app.editor.tool(), Tool::Select);
    assert!(app.layout.contains_key("label"));
    let file = app.layout["File"].center();
    assert!(app.layout["menu"].contains(file));
    click(&mut app, &ctx, file);
    let new = app.layout["New"].center();
    click(&mut app, &ctx, new);
    assert!(app.editor.design().cells.is_empty());
    let view = app.layout["View"].center();
    click(&mut app, &ctx, view);
    let zoom = app.layout["Zoom in"].center();
    let before = app.camera.zoom;
    click(&mut app, &ctx, zoom);
    assert!(app.camera.zoom > before);
    assert_eq!(ctx.zoom_factor(), 1.);
    assert_eq!(app.layout["simulation"], panel);
    assert!(panel.contains(app.layout["Simulation heading"].center()));
}

#[test]
fn painted_charge_matches_serialized_diagonals_zero_and_fractional() {
    let mut d = Design::empty();
    let id = d.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    let ctx = egui::Context::default();
    let camera = Camera {
        zoom: 8.,
        center: Vec2::ZERO,
    };
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.));
    for polarization in [-1., -0.5, 0., 0.5, 1.] {
        d.edit_cell(
            id,
            CellEdit {
                function: Some(Function::Fixed),
                polarization: Some(polarization),
                ..Default::default()
            },
        )
        .unwrap();
        // Ensure we paint serialized charge, not an editor-side cached draft.
        let saved = Design::parse(&d.text()).unwrap();
        let cell = &saved.cells[0];
        let output = ctx.run(Default::default(), |ctx| {
            presentation::paint_cell(&ctx.debug_painter(), cell, &camera, rect, false);
        });
        let fills: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| {
                if let egui::Shape::Circle(circle) = &s.shape {
                    (circle.fill != Color32::TRANSPARENT).then_some(circle)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(fills.len(), if polarization.abs() == 1. { 2 } else { 4 });
        for dot in cell.dots {
            let fraction = presentation::occupancy(dot.charge).unwrap();
            let pos = camera.screen(rect, dot.x, dot.y);
            let fill = fills.iter().find(|f| f.center == pos);
            if fraction == 0. {
                assert!(fill.is_none());
            } else {
                let fill = fill.unwrap();
                assert!(
                    (fill.radius - dot.diameter as f32 * camera.zoom / 2. * fraction as f32).abs()
                        < 1e-5
                );
                assert_eq!(fill.fill, presentation::PHASE_COLORS[cell.clock]);
            }
        }
        if polarization == 1. {
            assert!(fills
                .iter()
                .any(|f| f.center == camera.screen(rect, cell.dots[0].x, cell.dots[0].y)));
        }
        if polarization == -1. {
            assert!(fills
                .iter()
                .any(|f| f.center == camera.screen(rect, cell.dots[1].x, cell.dots[1].y)));
        }
    }
    // A normal cell with all-zero saved charge must not acquire two guessed electrons.
    let mut cell = d.cell(id).unwrap().clone();
    cell.function = Function::Normal;
    for dot in &mut cell.dots {
        dot.charge = 0.;
    }
    let output = ctx.run(Default::default(), |ctx| {
        presentation::paint_cell(&ctx.debug_painter(), &cell, &camera, rect, false)
    });
    assert!(!output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Circle(c) if c.fill!=Color32::TRANSPARENT)));
}

#[test]
fn actual_background_worker_completes_and_retains_results_panel() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.replace_document(
        Design::parse(include_str!("../../../examples/wire.qca")).unwrap(),
        None,
    );
    app.config.samples = 32;
    app.start();
    assert!(app.job.is_some());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.job.is_some() && std::time::Instant::now() < deadline {
        app.poll(&ctx);
        std::thread::yield_now();
    }
    assert!(app.result.is_some(), "{}", app.status);
    assert_eq!(app.result.as_ref().unwrap().samples, 32);
    frame(&mut app, &ctx, vec![], false);
    assert!(app.layout.contains_key("simulation"));
}

fn substrate_document(spacing: f64) -> Design {
    let text=Design::empty().text().replace("[#TYPE:QCADLayer]",&format!(
        "[TYPE:QCADSubstrate]\n[TYPE:QCADDesignObject]\nbounding_box.xWorld=-3\nbounding_box.yWorld=7\n[#TYPE:QCADDesignObject]\ngrid_spacing={spacing}\n[#TYPE:QCADSubstrate]\n[#TYPE:QCADLayer]"));
    Design::parse(&text).unwrap()
}
#[test]
fn substrate_grid_is_loaded_and_invalid_grid_load_is_atomic() {
    let mut app = App::default();
    app.replace_document(
        substrate_document(23.),
        Some(PathBuf::from("substrate.qca")),
    );
    assert_eq!(app.grid(), Grid::new(-3., 7., 23.).unwrap());
    app.add_at(15., 3.);
    assert_eq!(
        (
            app.editor.design().cells[0].x,
            app.editor.design().cells[0].y
        ),
        (20., 7.)
    );
    let key = app.run_key();
    let layers = app.show_layers.clone();
    app.replace_document(substrate_document(0.), None);
    assert_eq!(
        app.run_key(),
        key,
        "a rejected load must preserve the current session"
    );
    assert_eq!(app.path, Some(PathBuf::from("substrate.qca")));
    assert_eq!(app.show_layers, layers);
    assert_eq!(app.grid(), Grid::new(-3., 7., 23.).unwrap());
    assert!(app.status.contains("Invalid substrate grid"));
}

#[test]
fn different_layer_overlap_is_allowed_same_layer_move_is_atomic() {
    let text=Design::empty().text().replace("[#TYPE:DESIGN]","[TYPE:QCADLayer]\ntype=1\nstatus=0\npszDescription=Upper\n[#TYPE:QCADLayer]\n[#TYPE:DESIGN]");
    let mut app = App::default();
    app.replace_document(Design::parse(&text).unwrap(), None);
    app.add_at(0., 0.);
    app.layer = 1;
    app.add_at(0., 0.);
    assert_eq!(app.editor.design().cells.len(), 2);
    app.add_at(40., 0.);
    let key = app.editor.identity();
    app.dx = -40.;
    app.move_selected();
    assert_eq!(app.editor.identity(), key);
    assert_eq!(
        app.editor.design().cell(app.selected().unwrap()).unwrap().x,
        40.
    );
}

#[test]
fn occupancy_and_phase_are_not_role_or_logic_guesses() {
    let mut d = Design::empty();
    let id = d.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    for role in [
        Function::Normal,
        Function::Input,
        Function::Output,
        Function::Fixed,
    ] {
        for phase in 0..4 {
            d.edit_cell(
                id,
                CellEdit {
                    function: Some(role),
                    clock: Some(phase),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(
                presentation::cell_color(d.cell(id).unwrap()),
                presentation::PHASE_COLORS[phase]
            );
        }
    }
    for p in [-1., -0.5, 0., 0.5, 1.] {
        d.edit_cell(
            id,
            CellEdit {
                polarization: Some(p),
                ..Default::default()
            },
        )
        .unwrap();
        let c = d.cell(id).unwrap();
        assert!((presentation::occupancy(c.dots[0].charge).unwrap() - (1. + p) / 2.).abs() < 1e-6);
        assert!((presentation::occupancy(c.dots[1].charge).unwrap() - (1. - p) / 2.).abs() < 1e-6);
    }
    assert_eq!(presentation::occupancy(f64::NAN), None);
}

#[test]
fn select_click_only_has_no_history() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.add_at(0., 0.);
    app.editor.mark_saved();
    let identity = app.editor.identity();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let pos = app.layout["viewport"].center();
    click(&mut app, &ctx, pos);
    assert_eq!(app.editor.identity(), identity);
    assert!(!app.editor.is_dirty());
    app.undo();
    assert!(app.editor.design().cells.is_empty());
}

#[test]
fn double_click_empty_places_once_with_defaults_and_preserves_mode() {
    for action in [Action::Select, Action::Add] {
        let ctx = egui::Context::default();
        let mut app = App::default();
        app.set_action(action);
        app.placement.clock = 3;
        app.placement.function = Function::Input;
        app.placement.label = "quick".into();
        frame(&mut app, &ctx, vec![], false);
        frame(&mut app, &ctx, vec![], false);
        let pos = app.layout["viewport"].center() + Vec2::new(13., 11.);
        let expected = app
            .grid()
            .snap(
                app.camera.world(app.layout["viewport"], pos).0,
                app.camera.world(app.layout["viewport"], pos).1,
            )
            .unwrap();
        click(&mut app, &ctx, pos);
        click(&mut app, &ctx, pos);
        assert_eq!(app.editor.design().cells.len(), 1, "{action:?}");
        let cell = &app.editor.design().cells[0];
        assert_eq!((cell.x, cell.y), expected);
        assert_eq!(cell.clock, 3);
        assert_eq!(cell.function, Function::Input);
        assert_eq!(cell.label, "quick");
        assert_eq!(app.action, action);
        assert_eq!(app.editor.tool(), action.tool());
        app.undo();
        assert!(app.editor.design().cells.is_empty());
        assert!(!app.editor.can_undo());
    }
}

#[test]
fn double_click_existing_never_adds() {
    for action in [Action::Select, Action::Add] {
        let ctx = egui::Context::default();
        let mut app = App::default();
        app.add_at(0., 0.);
        app.set_action(action);
        frame(&mut app, &ctx, vec![], false);
        frame(&mut app, &ctx, vec![], false);
        let pos = app.layout["viewport"].center();
        click(&mut app, &ctx, pos);
        let identity = app.editor.identity();
        click(&mut app, &ctx, pos);
        assert_eq!(app.editor.identity(), identity, "{action:?}");
        assert_eq!(app.editor.design().cells.len(), 1);
    }
}

#[test]
fn double_click_busy_or_outside_does_not_add() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let outside = app.layout["simulation"].right_bottom() - Vec2::splat(10.);
    click(&mut app, &ctx, outside);
    click(&mut app, &ctx, outside);
    assert!(app.editor.design().cells.is_empty());
    let (_tx, rx) = mpsc::channel();
    app.job = Some(Job {
        key: app.run_key(),
        rx,
        cancel: Arc::new(AtomicBool::new(false)),
        progress: Arc::new(AtomicU32::new(0)),
    });
    let pos = app.layout["viewport"].center();
    click(&mut app, &ctx, pos);
    click(&mut app, &ctx, pos);
    assert!(app.editor.design().cells.is_empty());
}

#[test]
fn double_click_hidden_cell_or_snapped_overlap_is_atomic() {
    for hidden in [false, true] {
        let ctx = egui::Context::default();
        let mut app = App::default();
        app.add_at(0., 0.);
        app.editor.mark_saved();
        app.show_layers[0] = !hidden;
        frame(&mut app, &ctx, vec![], false);
        frame(&mut app, &ctx, vec![], false);
        // Just beyond the 18 nm cell body, but snaps onto its occupied center.
        let offset = if hidden { 0. } else { 19. };
        let pos = app.layout["viewport"].center() + Vec2::new(offset, 0.);
        let identity = app.editor.identity();
        click(&mut app, &ctx, pos);
        click(&mut app, &ctx, pos);
        assert_eq!(app.editor.design().cells.len(), 1);
        assert_eq!(app.editor.identity(), identity);
        assert!(!app.editor.is_dirty());
        app.undo();
        assert!(app.editor.design().cells.is_empty());
    }
}

#[test]
fn drawing_bounds_capture_does_not_place_or_move_cells() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.drawing.picking = true;
    app.set_action(Action::Add);
    frame(&mut app, &ctx, vec![], false);
    let viewport = app.layout["viewport"];
    let first = viewport.center() + Vec2::new(-40., -20.);
    let second = viewport.center() + Vec2::new(20., 30.);
    click(&mut app, &ctx, first);
    assert!(app.drawing.picking);
    click(&mut app, &ctx, second);
    assert!(!app.drawing.picking);
    assert!(app.editor.design().cells.is_empty());
    assert_eq!(app.drawing.bounds.width, 30.);
    assert_eq!(app.drawing.bounds.height, 25.);
}

#[test]
fn modal_new_requires_discard_and_cancel_preserves_edits() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.editor.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    app.new_document();
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    assert_eq!(app.editor.design().cells.len(), 1);
    let cancel = app.layout["file cancel"].center();
    click(&mut app, &ctx, cancel);
    assert!(app.file_prompt.is_none());
    assert!(app.editor.is_dirty());

    app.new_document();
    frame(&mut app, &ctx, vec![], false);
    let discard = app.layout["file discard"].center();
    click(&mut app, &ctx, discard);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    assert!(app.editor.design().cells.is_empty());
    assert!(!app.editor.is_dirty());
}

#[test]
fn substrate_edit_updates_snap_grid_through_undo_and_redo() {
    use qcadesigner_rs::legacy::AnnotationKind;
    let ctx = egui::Context::default();
    let mut app = App::default();
    let design = Design::parse(include_str!("../../../tests/reference/demux.qca")).unwrap();
    app.replace_document(design, None);
    app.drawing.open = true;
    app.drawing.selected = Some(1);
    app.drawing.bounds = app.editor.design().annotation(1).unwrap().bounds;
    app.drawing.bounds.x = -5.;
    app.drawing.kind = AnnotationKind::Substrate { spacing: 10. };
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let update = app.layout["update drawing object"].center();
    click(&mut app, &ctx, update);
    assert_eq!((app.grid().origin_x, app.grid().spacing), (-5., 10.));
    app.undo();
    assert_eq!((app.grid().origin_x, app.grid().spacing), (0., 20.));
    app.redo();
    assert_eq!((app.grid().origin_x, app.grid().spacing), (-5., 10.));
}

#[test]
fn ruler_axis_aligned_pick_and_update_are_undoable() {
    use qcadesigner_rs::legacy::AnnotationKind;
    let ctx = egui::Context::default();
    let mut app = App::default();
    app.drawing.kind = AnnotationKind::Ruler {
        rgb: [0, 65535, 65535],
    };
    app.drawing.picking = true;
    frame(&mut app, &ctx, vec![], false);
    let center = app.layout["viewport"].center();
    click(&mut app, &ctx, center + Vec2::new(-40., 30.));
    click(&mut app, &ctx, center + Vec2::new(40., 30.));
    let horizontal = app.drawing.bounds;
    assert_eq!((horizontal.width, horizontal.height), (40., 0.));
    assert!(!app.drawing.picking);
    assert!(app.editor.design().cells.is_empty());

    app.drawing.open = true;
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let add = app.layout["update drawing object"].center();
    click(&mut app, &ctx, add);
    assert_eq!(
        app.editor.design().annotation(1).unwrap().bounds,
        horizontal
    );
    app.drawing.bounds.width = 0.;
    app.drawing.bounds.height = 60.;
    let update = app.layout["update drawing object"].center();
    click(&mut app, &ctx, update);
    assert_eq!(
        app.editor.design().annotation(1).unwrap().bounds.height,
        60.
    );
    app.undo();
    assert_eq!(
        app.editor.design().annotation(1).unwrap().bounds,
        horizontal
    );
    app.redo();
    assert_eq!(
        app.editor.design().annotation(1).unwrap().bounds.height,
        60.
    );
}

#[test]
fn print_dialog_exports_two_tiles_when_selected() {
    let html = print_dialog_export(false, None, false, None);
    assert_eq!(html.matches("<section class=\"print-tile\"").count(), 2);
    assert!(html.contains("Page 2/2 · Column 2, row 1"));
}

#[test]
fn print_dialog_fixed_scale_paginates_oversized_design() {
    let html = print_dialog_export(true, None, false, None);
    assert_eq!(html.matches("<section class=\"print-tile\"").count(), 4);
    assert!(html.contains("Page 4/4 · Column 4, row 1"));
    assert!(html.contains("viewBox=\"-72 -130.5 186 261\""));
}

#[test]
fn print_dialog_left_margin_changes_fixed_scale_sheet_count() {
    let html = print_dialog_export(true, Some("60"), false, None);
    assert!(html.contains("margin:12mm 12mm 12mm 60mm"));
    assert_eq!(html.matches("<section class=\"print-tile\"").count(), 5);
    assert!(html.contains("viewBox=\"-45 -130.5 138 261\""));
}

#[test]
fn print_dialog_unchecking_distant_layer_excludes_content_and_bounds() {
    let html = print_dialog_export(true, None, true, None);
    assert_eq!(html.matches("<section class=\"print-tile\"").count(), 1);
    assert!(html.contains("viewBox=\"-63 -130.5 186 261\""));
    assert!(!html.contains(">FAR</text>"));
}

#[test]
fn print_dialog_custom_paper_controls_fixed_scale_pagination() {
    let html = print_dialog_export(true, None, false, Some(["140", "240"]));
    assert!(html.contains("@page{size:140mm 240mm;margin:12mm}"));
    assert_eq!(html.matches("<section class=\"print-tile\"").count(), 6);
    assert!(html.contains("viewBox=\"-48 -102 116 204\""));
}

#[test]
fn print_dialog_uses_legacy_preset_and_converts_margins_to_mm() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    let mut design = Design::parse(include_str!("../../../tests/reference/wire.qca")).unwrap();
    design.move_cell(4, 540., 0.).unwrap();
    app.replace_document(design, None);
    app.prompt_file(FileAction::Print);
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);

    let picker = app.layout["file paper preset"].center();
    click(&mut app, &ctx, picker);
    let legal = app.layout["file paper Legal"].center();
    click(&mut app, &ctx, legal);
    let inches = app.layout["file paper inches"].center();
    click(&mut app, &ctx, inches);
    let margin = app.layout["file margin left"].center();
    click(&mut app, &ctx, margin);
    frame(&mut app, &ctx, vec![egui::Event::Text("1".into())], false);
    frame(&mut app, &ctx, vec![key(Key::Enter)], false);
    let tiles = app.layout["file tile"].center();
    click(&mut app, &ctx, tiles);
    let fixed = app.layout["file fixed scale"].center();
    click(&mut app, &ctx, fixed);

    let path = std::env::temp_dir().join(format!("qca-gui-legal-{}.html", std::process::id()));
    set_file_dialog_path(&mut app, &ctx, &path);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    let html = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let (paper, _) = html
        .split_once("@page{size:")
        .unwrap()
        .1
        .split_once(';')
        .unwrap();
    let dimensions: Vec<f64> = paper
        .split_whitespace()
        .map(|size| size.strip_suffix("mm").unwrap().parse().unwrap())
        .collect();
    assert!((dimensions[0] - 215.9).abs() < 1e-9);
    assert!((dimensions[1] - 355.6).abs() < 1e-9);
    assert!(html.contains("margin:12mm 12mm 12mm 25.4mm"));
    assert_eq!(html.matches("<section class=\"print-tile\"").count(), 4);
}

#[test]
fn print_dialog_exports_postscript_and_updates_the_suffix() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    let mut design = Design::parse(include_str!("../../../tests/reference/wire.qca")).unwrap();
    design.move_cell(4, 540., 0.).unwrap();
    app.replace_document(design, None);
    app.prompt_file(FileAction::Print);
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);

    let base = std::env::temp_dir().join(format!("qca-gui-postscript-{}", std::process::id()));
    set_file_dialog_path(&mut app, &ctx, &base.with_extension("html"));
    let postscript = app.layout["file print PostScript"].center();
    click(&mut app, &ctx, postscript);
    let layers = app.layout["file tile"].center();
    click(&mut app, &ctx, layers);
    let fixed = app.layout["file fixed scale"].center();
    click(&mut app, &ctx, fixed);
    let margin = app.layout["file margin left"].center();
    click(&mut app, &ctx, margin);
    frame(&mut app, &ctx, vec![egui::Event::Text("60".into())], false);
    frame(&mut app, &ctx, vec![key(Key::Enter)], false);

    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    let path = base.with_extension("ps");
    let ps = std::fs::read_to_string(&path).unwrap();
    assert!(!base.with_extension("html").exists());
    assert_eq!(
        app.status,
        format!("Exported PostScript to {}", path.display())
    );
    assert!(ps.starts_with("%!PS-Adobe-3.0\n"));
    assert!(ps.contains("%%Pages: 5\n"));
    assert_eq!(ps.matches("\nshowpage\n").count(), 5);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn print_dialog_checks_extension_and_confirms_the_actual_output_path() {
    let ctx = egui::Context::default();
    let mut app = App::default();
    let design = Design::parse(include_str!("../../../tests/reference/wire.qca")).unwrap();
    app.replace_document(design, None);
    app.prompt_file(FileAction::Print);
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    let base = std::env::temp_dir().join(format!("qca-gui-print-suffix-{}", std::process::id()));
    let mismatched = base.with_extension("ps");
    set_file_dialog_path(&mut app, &ctx, &mismatched);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    assert!(!mismatched.exists());
    assert!(app.file_prompt.is_some());

    let html = base.with_extension("html");
    std::fs::write(&html, "existing").unwrap();
    set_file_dialog_path(&mut app, &ctx, &base);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    assert_eq!(std::fs::read_to_string(&html).unwrap(), "existing");
    let confirm = app.layout["file overwrite"].center();
    click(&mut app, &ctx, confirm);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    assert!(std::fs::read_to_string(&html)
        .unwrap()
        .starts_with("<!doctype html>"));
    assert_eq!(app.status, format!("Exported HTML to {}", html.display()));
    assert!(!base.exists());
    std::fs::remove_file(html).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn print_dialog_submits_only_an_explicit_valid_queue_and_reports_the_result() {
    use qcadesigner_rs::print::{self, Margins, Options, PageOrder, TileSizing, Tiles};
    use std::time::{Duration, Instant};

    let ctx = egui::Context::default();
    let mut app = App::default();
    let mut design = Design::parse(include_str!("../../../tests/reference/wire.qca")).unwrap();
    design.move_cell(4, 540., 0.).unwrap();
    let mut expected = Vec::new();
    print::write_postscript(
        &design,
        "QCA design",
        Options {
            tiles: Some(Tiles {
                sizing: TileSizing::Fixed { mm_per_nm: 1. },
                center: true,
                order: PageOrder::Across,
            }),
            margins: Margins {
                left: 60.,
                ..Margins::default()
            },
            ..Options::default()
        },
        &mut expected,
    )
    .unwrap();
    app.replace_document(design, None);
    let (submit, received) = mpsc::channel();
    let (release, pending) = mpsc::channel();
    let pending = std::sync::Mutex::new(pending);
    app.print_transport = Some(Arc::new(move |job, postscript| {
        submit
            .send((job.queue().to_owned(), postscript.to_vec()))
            .unwrap();
        if job.queue() == "Rejected" {
            Err("fake queue rejected the job".into())
        } else {
            pending
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .map_err(|error| error.to_string())
        }
    }));

    let export =
        std::env::temp_dir().join(format!("qca-queue-fallback-{}.html", std::process::id()));
    for queue in ["Rejected", "Lab_A4"] {
        app.prompt_file(FileAction::Print);
        frame(&mut app, &ctx, vec![], false);
        frame(&mut app, &ctx, vec![], false);
        set_file_dialog_path(&mut app, &ctx, &export);
        let printer = app.layout["file print printer"].center();
        click(&mut app, &ctx, printer);
        set_file_dialog_text(&mut app, &ctx, "file print queue", "queue;invalid".into());
        let action = app.layout["file submit"].center();
        click(&mut app, &ctx, action);
        assert!(app.file_prompt.is_some());
        assert!(received.try_recv().is_err());

        set_file_dialog_text(&mut app, &ctx, "file print queue", queue.into());
        let tile = app.layout["file tile"].center();
        click(&mut app, &ctx, tile);
        let scale = app.layout["file fixed scale"].center();
        click(&mut app, &ctx, scale);
        let margin = app.layout["file margin left"].center();
        click(&mut app, &ctx, margin);
        frame(&mut app, &ctx, vec![egui::Event::Text("60".into())], false);
        frame(&mut app, &ctx, vec![key(Key::Enter)], false);
        assert!(received.try_recv().is_err());

        let action = app.layout["file submit"].center();
        click(&mut app, &ctx, action);
        let (destination, document) = received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(destination, queue);
        assert_eq!(document, expected);
        if queue == "Lab_A4" {
            assert_eq!(app.status, "Submitting PostScript to Lab_A4");
            app.prompt_file(FileAction::Print);
            frame(&mut app, &ctx, vec![], false);
            frame(&mut app, &ctx, vec![], false);
            let printer = app.layout["file print printer"].center();
            click(&mut app, &ctx, printer);
            set_file_dialog_text(&mut app, &ctx, "file print queue", queue.into());
            let action = app.layout["file submit"].center();
            click(&mut app, &ctx, action);
            assert!(app.file_prompt.is_some());
            assert!(received.try_recv().is_err());
            release.send(()).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.pending_print.is_some() && Instant::now() < deadline {
            frame(&mut app, &ctx, vec![], false);
            thread::yield_now();
        }
        assert!(app.pending_print.is_none());
        assert!(!export.exists());
        assert!(received.try_recv().is_err());
        if queue == "Rejected" {
            assert_eq!(
                app.status,
                "Print submission to Rejected failed: fake queue rejected the job"
            );
        } else {
            assert_eq!(app.status, "PostScript submitted to Lab_A4");
        }
    }
}

fn print_dialog_export(
    fixed: bool,
    left_margin: Option<&str>,
    exclude_layer: bool,
    custom_paper: Option<[&str; 2]>,
) -> String {
    let ctx = egui::Context::default();
    let mut app = App::default();
    let mut design = Design::parse(include_str!("../../../tests/reference/wire.qca")).unwrap();
    if exclude_layer {
        let layer = design.add_layer("Distant").unwrap();
        let mut cell = NewCell::at(layer, 600., 0.);
        cell.properties.label = Some("FAR".into());
        cell.properties.function = Some(Function::Output);
        design.add_cell(cell).unwrap();
    } else if fixed {
        design.move_cell(4, 540., 0.).unwrap();
    }
    app.replace_document(design, None);
    app.prompt_file(FileAction::Print);
    frame(&mut app, &ctx, vec![], false);
    frame(&mut app, &ctx, vec![], false);
    if let Some([width, height]) = custom_paper {
        let toggle = app.layout["file custom paper"].center();
        click(&mut app, &ctx, toggle);
        for (field, value) in [("file paper width", width), ("file paper height", height)] {
            let entry = app.layout[field].center();
            click(&mut app, &ctx, entry);
            frame(&mut app, &ctx, vec![egui::Event::Text(value.into())], false);
            frame(&mut app, &ctx, vec![key(Key::Enter)], false);
        }
    }
    let toggle = app.layout["file tile"].center();
    click(&mut app, &ctx, toggle);
    if fixed {
        let mode = app.layout["file fixed scale"].center();
        click(&mut app, &ctx, mode);
    }
    if let Some(value) = left_margin {
        let left = app.layout["file margin left"].center();
        click(&mut app, &ctx, left);
        frame(&mut app, &ctx, vec![egui::Event::Text(value.into())], false);
        frame(&mut app, &ctx, vec![key(Key::Enter)], false);
    }
    if exclude_layer {
        let header = app.layout["file print layers"].center();
        click(&mut app, &ctx, header);
        ctx.style_mut(|style| style.animation_time = 0.);
        frame(&mut app, &ctx, vec![], false);
        frame(&mut app, &ctx, vec![], false);
        let layer = app.layout["file print second layer"].center();
        click(&mut app, &ctx, layer);
    }
    let path = std::env::temp_dir().join(format!(
        "qca-gui-tiles-{}-{fixed}-{exclude_layer}-{}-{}.html",
        std::process::id(),
        custom_paper.is_some(),
        left_margin.unwrap_or("default")
    ));
    set_file_dialog_path(&mut app, &ctx, &path);
    let submit = app.layout["file submit"].center();
    click(&mut app, &ctx, submit);
    let html = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("could not read {}: {e}; {}", path.display(), app.status));
    std::fs::remove_file(path).unwrap();
    html
}

fn set_file_dialog_path(app: &mut App, ctx: &egui::Context, path: &std::path::Path) {
    set_file_dialog_text(app, ctx, "file path", path.to_string_lossy().into_owned());
}

fn set_file_dialog_text(app: &mut App, ctx: &egui::Context, field: &str, value: String) {
    let entry = app.layout[field].center();
    click(app, ctx, entry);
    frame(
        app,
        ctx,
        vec![
            egui::Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            },
            egui::Event::Text(value),
        ],
        true,
    );
    frame(app, ctx, vec![], false);
}
