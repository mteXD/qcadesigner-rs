use qcadesigner_rs::{
    editor::{Editor, Grid},
    legacy::{CellEdit, Design, Function, NewCell},
};

fn wire() -> Design {
    Design::parse(include_str!("../examples/wire.qca")).unwrap()
}

#[test]
fn lossless_line_endings_and_unknown_records() {
    for text in [
        include_str!("../examples/wire.qca").to_owned(),
        include_str!("../examples/wire.qca").replace('\n', "\r\n"),
        include_str!("../examples/wire.qca").replacen('\n', "\r\n", 4),
    ] {
        let text = text.replace("type=1", "future=opaque\ntype=1");
        assert_eq!(Design::parse(&text).unwrap().text(), text);
    }
}

#[test]
fn empty_add_edit_delete_and_stable_ids() {
    let mut d = Design::empty();
    let a = d.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    let b = d.add_cell(NewCell::at(0, 20., 0.)).unwrap();
    d.delete_cells(&[a]).unwrap();
    d.move_cell(b, 20., 0.).unwrap();
    assert_eq!(d.cell(b).unwrap().x, 40.);
    let c = d.add_cell(NewCell::at(0, 60., 0.)).unwrap();
    assert!(c > b);
    d.edit_cell(
        b,
        CellEdit {
            clock: Some(3),
            function: Some(Function::Fixed),
            polarization: Some(-0.75),
            label: Some("fixed".into()),
        },
    )
    .unwrap();
    let cell = d.cell(b).unwrap();
    assert_eq!(
        (cell.clock, cell.function, cell.label.as_str()),
        (3, Function::Fixed, "fixed")
    );
    assert!((cell.dots[0].charge - 0.801088231e-19 * 0.25).abs() < 1e-35);
    assert!((cell.dots[1].charge - 0.801088231e-19 * 1.75).abs() < 1e-35);
    Design::parse(&d.text()).unwrap();
}

#[test]
fn failed_operations_are_atomic_and_overlap_is_layer_local() {
    let mut d = wire();
    let before = d.text();
    assert!(d.add_cell(NewCell::at(0, 0., 0.)).is_err());
    assert!(d
        .edit_cell(
            1,
            CellEdit {
                clock: Some(4),
                ..Default::default()
            }
        )
        .is_err());
    assert!(d.delete_cells(&[1, 99999]).is_err());
    assert_eq!(d.text(), before);
    let mut text = before.replace(
        "[#TYPE:DESIGN]",
        "[TYPE:BUS]\nopaque=1\n[#TYPE:BUS]\n[#TYPE:DESIGN]",
    );
    let mut bus = Design::parse(&text).unwrap();
    assert!(bus.delete_cells(&[1]).is_err());
    assert!(bus.add_cell(NewCell::at(0, 500., 0.)).is_err());
    assert!(bus
        .edit_cell(
            1,
            CellEdit {
                function: Some(Function::Normal),
                ..Default::default()
            }
        )
        .is_err());
    assert_eq!(bus.text(), text);
    bus.edit_cell(
        1,
        CellEdit {
            clock: Some(2),
            ..Default::default()
        },
    )
    .unwrap();
    text.clear();
}

#[test]
fn grid_matches_c_negative_ties() {
    let g = Grid::new(3., -7., 20.).unwrap();
    assert_eq!(g.snap(-7., -17.).unwrap(), (-17., -27.));
    assert_eq!(g.snap(13., 3.).unwrap(), (23., 13.));
    assert!(Grid::new(0., 0., 0.).is_err());
}

#[test]
fn history_savepoints_branch_ids_and_drag_atomicity() {
    let mut e = Editor::new(Design::empty());
    let a = e.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    e.mark_saved();
    e.select([a]).unwrap();
    let identity = e.identity();
    e.begin_drag().unwrap();
    e.preview_drag(20., 0.).unwrap();
    e.cancel_drag();
    assert_eq!(e.design().cell(a).unwrap().x, 0.);
    assert_eq!(e.identity(), identity);
    assert!(!e.is_dirty());
    e.translate_selection(20., 0.).unwrap();
    assert!(e.is_dirty());
    assert_ne!(e.identity(), identity);
    assert!(e.undo());
    assert!(!e.is_dirty());
    assert_eq!(e.identity(), identity);
    let b = e.add_cell(NewCell::at(0, 40., 0.)).unwrap();
    assert!(e.undo());
    let c = e.add_cell(NewCell::at(0, 60., 0.)).unwrap();
    assert!(c > b);
    assert!(!e.redo());
}

#[test]
fn unknown_nested_fields_are_not_edited_or_translated() {
    let unknown = "[TYPE:FUTURE]\nx=opaque\ny=opaque\ncharge=opaque\ncell_options.clock=opaque\npsz=opaque\n[#TYPE:FUTURE]\n";
    let text = include_str!("../examples/wire.qca").replacen(
        "[#TYPE:QCADCell]",
        &format!("{unknown}[#TYPE:QCADCell]"),
        1,
    );
    let mut d = Design::parse(&text).unwrap();
    d.move_cell(1, -20., 0.).unwrap();
    d.edit_cell(
        1,
        CellEdit {
            clock: Some(2),
            function: Some(Function::Fixed),
            polarization: Some(1.),
            label: Some("new=label".into()),
        },
    )
    .unwrap();
    assert!(d.text().contains(unknown));
    assert_eq!(d.cell(1).unwrap().dots[0].charge, 1.602176462e-19);
    assert_eq!(d.cell(1).unwrap().dots[1].charge, 0.);
}

#[test]
fn substrate_and_multilayer_insertion_mapping() {
    let text = Design::empty().text().replace("[#TYPE:DESIGN]", "[TYPE:QCADLayer]\ntype=1\nstatus=0\npszDescription=Second\n[#TYPE:QCADLayer]\n[TYPE:QCADSubstrate]\n[TYPE:QCADDesignObject]\nx=1000\ny=1000\nbounding_box.xWorld=3\nbounding_box.yWorld=-7\n[#TYPE:QCADDesignObject]\ngrid_spacing=20\n[#TYPE:QCADSubstrate]\n[#TYPE:DESIGN]");
    let mut d = Design::parse(&text).unwrap();
    let upper = d.add_cell(NewCell::at(1, 0., 0.)).unwrap();
    let lower = d.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    assert_eq!(d.cell_index(lower).unwrap(), 0);
    assert_eq!(d.cell_index(upper).unwrap(), 1);
    assert_eq!(d.cell(upper).unwrap().layer, 1);
    assert_eq!(
        Grid::from_design(&d).unwrap()[0],
        Grid::new(3., -7., 20.).unwrap()
    );
    d.delete_cells(&[lower, lower]).unwrap();
    assert_eq!(d.cell_index(upper).unwrap(), 0);
    d.move_cell(upper, 20., 0.).unwrap();
}

#[test]
fn atomic_group_moves_and_edits_and_preview() {
    let mut d = wire();
    d.add_cell(NewCell::at(0, 40., 0.)).unwrap();
    d.edit_cell(
        1,
        CellEdit {
            function: Some(Function::Fixed),
            ..Default::default()
        },
    )
    .unwrap();
    let mut e = Editor::new(d);
    e.select([1, 2]).unwrap();
    let before = e.design().text();
    let identity = e.identity();
    assert!(e.translate_selection(20., 0.).is_err());
    assert_eq!(e.design().text(), before);
    assert_eq!(e.identity(), identity);
    assert!(e
        .edit_selection(CellEdit {
            polarization: Some(0.5),
            ..Default::default()
        })
        .is_err());
    assert_eq!(e.design().text(), before);
    e.select([1]).unwrap();
    e.begin_drag().unwrap();
    e.preview_drag(-20., 0.).unwrap();
    assert_eq!(e.design().cell(1).unwrap().x, 0.);
    assert_eq!(e.preview_design().cell(1).unwrap().x, -20.);
    assert!(e.preview_drag(20., 0.).is_err());
    assert_eq!(e.preview_design().cell(1).unwrap().x, -20.);
    e.commit_drag().unwrap();
    assert!(e.undo());
    assert_eq!(e.design().text(), before);
    assert!(!e.can_undo());
    assert!(e.redo());
    e.delete_selection().unwrap();
    assert!(e.selection().is_empty());
    assert!(e.undo());
    assert!(e.selection().contains(&1));
}

#[test]
fn noops_invalid_labels_and_empty_deletion() {
    let mut e = Editor::new(wire());
    e.select([1]).unwrap();
    let before = e.design().text();
    let identity = e.identity();
    e.translate_selection(0., 0.).unwrap();
    e.edit_selection(CellEdit::default()).unwrap();
    assert_eq!(identity, e.identity());
    assert!(!e.can_undo());
    assert!(e
        .edit_selection(CellEdit {
            label: Some("a\n[#TYPE:QCADCell]".into()),
            ..Default::default()
        })
        .is_err());
    assert_eq!(e.design().text(), before);
    let mut d = Design::empty();
    let id = d.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    d.delete_cells(&[id]).unwrap();
    assert!(d.cells.is_empty());
    assert_eq!(d.text(), Design::empty().text());
    assert!(d.add_cell(NewCell::at(0, f64::MAX, f64::MAX)).is_err());
}

#[test]
fn attached_label_and_dot_geometry_translate_exactly() {
    let mut d = wire();
    let old = d.cell(1).unwrap().clone();
    d.move_cell(1, -10.25, 5.5).unwrap();
    let cell = d.cell(1).unwrap();
    for (a, b) in old.dots.iter().zip(cell.dots) {
        assert_eq!(b.x, a.x - 10.25);
        assert_eq!(b.y, a.y + 5.5);
        assert_eq!(b.charge, a.charge);
    }
    assert!(d
        .text()
        .contains("x=-10.250000000000000\ny=-9.500000000000000"));
    assert!(d.text().contains(
        "bounding_box.xWorld=-15.250000000000000\nbounding_box.yWorld=-15.500000000000000"
    ));
}

#[test]
fn edited_crlf_and_unknown_layer_records_remain_lossless() {
    let text = include_str!("../examples/wire.qca").replace('\n', "\r\n");
    let opaque = "[TYPE:FutureDrawing]\r\nx=not_a_number\r\ncustom=  whitespace  \r\n[#TYPE:FutureDrawing]\r\n";
    let text = text.replace("[#TYPE:QCADLayer]", &format!("{opaque}[#TYPE:QCADLayer]"));
    let mut d = Design::parse(&text).unwrap();
    d.edit_cell(
        1,
        CellEdit {
            clock: Some(3),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        d.text(),
        text.replacen("cell_options.clock=0", "cell_options.clock=3", 1)
    );
    let added = d.add_cell(NewCell::at(0, -40., 0.)).unwrap();
    d.delete_cells(&[added]).unwrap();
    assert_eq!(
        d.text(),
        text.replacen("cell_options.clock=0", "cell_options.clock=3", 1)
    );
    assert!(!d.text().replace("\r\n", "").contains('\n'));
}

#[test]
fn selection_tools_and_cross_session_identity() {
    use qcadesigner_rs::editor::Tool;
    let mut e = Editor::new(wire());
    assert_ne!(e.identity(), Editor::new(wire()).identity());
    e.select([1]).unwrap();
    e.begin_drag().unwrap();
    assert!(e.select([9999]).is_err());
    assert!(e.is_dragging());
    assert!(e.selection().contains(&1));
    e.set_tool(Tool::Pan);
    assert_eq!(e.tool(), Tool::Pan);
    assert!(!e.is_dragging());
    assert!(!e.is_dirty());
}

#[test]
fn savepoint_only_changes_after_successful_save() {
    let path = std::env::temp_dir().join(format!("qca-editor-{}-test.qca", std::process::id()));
    let mut e = Editor::new(Design::empty());
    let id = e.add_cell(NewCell::at(0, 0., 0.)).unwrap();
    assert!(e.save(path.join("missing-directory")).is_err());
    assert!(e.is_dirty());
    e.save(&path).unwrap();
    assert!(!e.is_dirty());
    assert_eq!(Design::load(&path).unwrap().text(), e.design().text());
    e.select([id]).unwrap();
    e.begin_drag().unwrap();
    e.preview_drag(20., 0.).unwrap();
    assert!(e.save(&path).is_err());
    e.commit_drag().unwrap();
    assert!(e.is_dirty());
    assert!(e.undo());
    assert!(!e.is_dirty());
    assert!(e.redo());
    assert!(e.is_dirty());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn imports_pre_v2_cell_and_upgrades_on_save() {
    let mut text=String::from("[VERSION]\nqcadesigner_version=1.0\n[#VERSION]\n[DESIGN_OPTIONS]\ngrid_spacing=15\n[#DESIGN_OPTIONS]\n[QCELL]\nx=10\ny=20\ncell_width=18\ncell_height=18\nclock=1\nis_input=1\nlabel=In\nnumber_of_dots=4\n");
    for (x, y) in [(5.5, 15.5), (14.5, 15.5), (14.5, 24.5), (5.5, 24.5)] {
        text.push_str(&format!(
            "[QDOT]\nx={x}\ny={y}\ndiameter=5\ncharge=8.01088231e-20\n[#QDOT]\n"
        ));
    }
    text.push_str("[#QCELL]\n");
    let design = Design::parse(&text).unwrap();
    assert_eq!(design.cell(1).unwrap().label, "In");
    assert_eq!(design.cell(1).unwrap().function, Function::Input);
    assert_eq!(design.substrate_grids().unwrap(), vec![(0., 0., 15.)]);
    let copy = Design::parse(&design.text()).unwrap();
    assert_eq!(copy.cell(1).unwrap().dots[3].y, 24.5);
    assert!(Design::parse(&text.replace("[#QDOT]", "")).is_err());
}

#[test]
fn region_edits_are_undoable_and_only_apply_on_command() {
    use qcadesigner_rs::legacy::{AnnotationKind, Bounds};
    let design = Design::parse(include_str!("reference/wire.qca")).unwrap();
    let mut editor = Editor::new(design);
    let bounds = Bounds {
        x: 18.,
        y: -10.,
        width: 25.,
        height: 20.,
    };
    let id = editor
        .add_annotation(bounds, AnnotationKind::ClockRegion { phase: 3 })
        .unwrap();
    assert_eq!(editor.design().cells[1].clock, 0);
    assert_eq!(editor.apply_clock_region(id, Some(0)).unwrap(), 2);
    assert_eq!(editor.design().cells[1].clock, 3);
    assert!(editor.undo());
    assert_eq!(editor.design().cells[1].clock, 0);
    assert_eq!(editor.design().annotations()[0].bounds, bounds);
    assert!(editor.redo());
    editor.remove_annotation(id).unwrap();
    assert_eq!(editor.design().cells[1].clock, 3);
}

#[test]
fn legacy_substrate_edit_preserves_opaque_bytes_and_invalid_overlap_is_atomic() {
    use qcadesigner_rs::legacy::{AnnotationKind, Bounds};
    let content = include_str!("reference/demux.qca")
        .replace("grid_spacing=20.000000", "grid_spacing=20.000000\n[TYPE:FutureSubstrate]\nx=999\ngrid_spacing=9\n[#TYPE:FutureSubstrate]")
        .replace('\n', "\r\n");
    let mut design = Design::parse(&content).unwrap();
    assert_eq!(design.text(), content);
    let bounds = Bounds {
        x: 10.,
        y: -5.,
        width: 5800.,
        height: 3000.,
    };
    design
        .edit_annotation(1, bounds, AnnotationKind::Substrate { spacing: 12.5 })
        .unwrap();
    let expected=content.replace("x=3000.000000\r\ny=1500.000000","x=2910\r\ny=1495")
        .replacen("bounding_box.xWorld=0.000000\r\nbounding_box.yWorld=0.000000\r\nbounding_box.cxWorld=6000.000000","bounding_box.xWorld=10\r\nbounding_box.yWorld=-5\r\nbounding_box.cxWorld=5800",1)
        .replace("grid_spacing=20.000000","grid_spacing=12.5");
    assert_eq!(design.text(), expected);
    assert_eq!(design.substrate_grids().unwrap(), [(10., -5., 12.5)]);
    assert_eq!(
        Design::parse(&design.text())
            .unwrap()
            .annotation(1)
            .unwrap()
            .bounds,
        bounds
    );
    assert!(design
        .add_annotation(bounds, AnnotationKind::Substrate { spacing: 20. })
        .is_err());
    assert!(design
        .edit_annotation(1, bounds, AnnotationKind::Substrate { spacing: 0.5 })
        .is_err());
    assert_eq!(design.text(), expected);
}

#[test]
fn native_ruler_roundtrip_preserves_opaque_fields_and_unedited_bytes() {
    use qcadesigner_rs::legacy::{AnnotationKind, Bounds};
    let c_file = include_str!("reference/ruler-c.qca");
    let mut design = Design::parse(c_file).unwrap();
    assert_eq!(design.text(), c_file);
    let ruler = design.annotation(1).unwrap();
    let original = ruler.bounds;
    let kind = AnnotationKind::Ruler {
        rgb: [0, 65535, 65535],
    };
    assert_eq!(ruler.kind, kind);
    assert_eq!(
        original,
        Bounds {
            x: -10.,
            y: 25.,
            width: 80.,
            height: 0.
        }
    );
    design.edit_annotation(1, original, kind.clone()).unwrap();
    assert_eq!(design.text(), c_file);

    let opaque = c_file.replace("[#TYPE:QCADStretchyObject]\n[#TYPE:QCADRuler]",
        "[#TYPE:QCADStretchyObject]\n[TYPE:FutureRuler]\nbounding_box.xWorld=999\nx=777\n[#TYPE:FutureRuler]\n[#TYPE:QCADRuler]").replace('\n',"\r\n");
    let mut design = Design::parse(&opaque).unwrap();
    let moved = Bounds { x: -5., ..original };
    design.edit_annotation(1, moved, kind.clone()).unwrap();
    let expected = opaque
        .replace("x=30.000000\r\ny=25.000000", "x=35\r\ny=25.000000")
        .replace("bounding_box.xWorld=-10.000000", "bounding_box.xWorld=-5");
    assert_eq!(design.text(), expected);
    assert_eq!(
        Design::parse(&expected)
            .unwrap()
            .annotation(1)
            .unwrap()
            .bounds,
        moved
    );
    assert!(design
        .edit_annotation(1, Bounds { width: 0., ..moved }, kind)
        .is_err());
    assert_eq!(design.text(), expected);
}
