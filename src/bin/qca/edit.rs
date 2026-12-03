use super::*;
use qcadesigner_rs::legacy::{AnnotationKind, Bounds, CellEdit, Function, NewCell};
type Options = BTreeMap<String, String>;
fn required<T: std::str::FromStr>(m: &Options, k: &str) -> Result<T> {
    req(m, k)?.parse().map_err(|_| format!("invalid --{k}"))
}
fn ids(m: &Options) -> Result<Vec<usize>> {
    req(m, "cells")?.split(',').map(id).collect()
}
fn layer(m: &Options, k: &str) -> Result<usize> {
    required::<usize>(m, k)?
        .checked_sub(1)
        .ok_or_else(|| format!("--{k} starts at 1"))
}
fn props(m: &Options) -> Result<CellEdit> {
    Ok(CellEdit {
        clock: m.get("clock").map(|_| required(m, "clock")).transpose()?,
        function: m
            .get("role")
            .map(|s| match s.as_str() {
                "input" => Ok(Function::Input),
                "output" => Ok(Function::Output),
                "fixed" => Ok(Function::Fixed),
                "normal" => Ok(Function::Normal),
                _ => Err("unknown --role".to_string()),
            })
            .transpose()?,
        label: m.get("label").cloned(),
        polarization: m
            .get("polarization")
            .map(|_| required(m, "polarization"))
            .transpose()?,
    })
}
fn bounds(m: &Options) -> Result<Bounds> {
    Ok(Bounds {
        x: required(m, "x")?,
        y: required(m, "y")?,
        width: required(m, "width")?,
        height: required(m, "height")?,
    })
}
fn annotation(m: &Options, existing: Option<&AnnotationKind>) -> Result<AnnotationKind> {
    if m.contains_key("ruler") {
        if !required::<bool>(m, "ruler")?
            || ["label", "phase", "grid-spacing"]
                .iter()
                .any(|key| m.contains_key(*key))
        {
            return Err(
                "--ruler true selects a ruler and cannot be combined with another object type"
                    .into(),
            );
        }
        let rgb = match existing {
            Some(AnnotationKind::Ruler { rgb }) => *rgb,
            _ => [0, u16::MAX, u16::MAX],
        };
        return Ok(AnnotationKind::Ruler { rgb });
    }
    match (
        m.get("label"),
        m.get("phase"),
        m.get("grid-spacing"),
        existing,
    ) {
        (Some(text), None, None, _) => Ok(AnnotationKind::Label {
            text: text.clone(),
            rgb: match existing {
                Some(AnnotationKind::Label { rgb, .. }) => *rgb,
                _ => [65535; 3],
            },
        }),
        (None, Some(_), None, _) => Ok(AnnotationKind::ClockRegion {
            phase: required(m, "phase")?,
        }),
        (None, None, Some(_), _) => Ok(AnnotationKind::Substrate {
            spacing: required(m, "grid-spacing")?,
        }),
        (None, None, None, Some(kind)) => Ok(kind.clone()),
        _ => Err("provide one of --label, --phase, --grid-spacing or --ruler true".into()),
    }
}
pub(super) fn run(d: &mut Design, m: &Options) -> Result<()> {
    let op = req(m, "op")?;
    let allowed: &[&str] = match op.as_str() {
        "add-annotation" => &[
            "x",
            "y",
            "width",
            "height",
            "label",
            "phase",
            "grid-spacing",
            "ruler",
        ],
        "set-annotation" => &[
            "annotation",
            "x",
            "y",
            "width",
            "height",
            "label",
            "phase",
            "grid-spacing",
            "ruler",
        ],
        "remove-annotation" => &["annotation"],
        "apply-region" => &["annotation", "layer"],
        "add" => &["x", "y", "layer", "role", "clock", "label", "polarization"],
        "set" => &[
            "cells",
            "role",
            "clock",
            "label",
            "polarization",
            "ignore-energy",
        ],
        "delete" => &["cells"],
        "rotate" => &["cells", "degrees"],
        "copy" => &["cells", "dx", "dy", "layer"],
        "add-layer" | "remove-bus" => &["name"],
        "move-layer" => &["layer", "to"],
        "rename-layer" => &["layer", "name"],
        "remove-empty-layer" => &["layer"],
        "add-bus" => &["name", "cells"],
        _ => return Err(format!("unknown edit operation {op}")),
    };
    for k in m.keys() {
        if !matches!(k.as_str(), "output" | "op") && !allowed.contains(&k.as_str()) {
            return Err(format!("unexpected --{k} for edit {op}"));
        }
    }
    match op.as_str() {
        "add-annotation" => {
            let id = d.add_annotation(bounds(m)?, annotation(m, None)?)?;
            eprintln!("Added annotation {id}");
        }
        "set-annotation" => {
            let id = required(m, "annotation")?;
            let kind = annotation(m, Some(&d.annotation(id)?.kind))?;
            d.edit_annotation(id, bounds(m)?, kind)?;
        }
        "remove-annotation" => d.remove_annotation(required(m, "annotation")?)?,
        "apply-region" => {
            let n = d.apply_clock_region(
                required(m, "annotation")?,
                m.get("layer").map(|_| layer(m, "layer")).transpose()?,
            )?;
            eprintln!("Applied phase to {n} cells");
        }
        "add" => {
            let mut cell = NewCell::at(layer(m, "layer")?, required(m, "x")?, required(m, "y")?);
            cell.properties = props(m)?;
            d.add_cell(cell)?;
        }
        "set" => {
            if !["role", "clock", "label", "polarization", "ignore-energy"]
                .iter()
                .any(|k| m.contains_key(*k))
            {
                return Err("set requires a property".into());
            }
            for i in ids(m)? {
                d.edit_cell(i, props(m)?)?;
                if m.contains_key("ignore-energy") {
                    d.set_ignore_energy(i, required(m, "ignore-energy")?)?;
                }
            }
        }
        "delete" => d.delete_cells(&ids(m)?)?,
        "rotate" => d.rotate_dots(&ids(m)?, required(m, "degrees")?)?,
        "copy" => {
            let clip = d.copy_cells(&ids(m)?)?;
            d.paste(
                &clip,
                layer(m, "layer")?,
                required(m, "dx")?,
                required(m, "dy")?,
            )?;
        }
        "add-layer" => {
            d.add_layer(&req(m, "name")?)?;
        }
        "move-layer" => d.move_layer(layer(m, "layer")?, layer(m, "to")?)?,
        "rename-layer" => d.rename_layer(layer(m, "layer")?, &req(m, "name")?)?,
        "remove-empty-layer" => d.remove_empty_layer(layer(m, "layer")?)?,
        "add-bus" => d.define_bus(&req(m, "name")?, &ids(m)?)?,
        "remove-bus" => d.remove_bus(&req(m, "name")?)?,
        _ => unreachable!(),
    }
    write_new_design(d, m)
}
pub(super) fn write_new_design(d: &Design, m: &Options) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(req(m, "output")?)
        .map_err(|e| e.to_string())?;
    f.write_all(d.text().as_bytes()).map_err(|e| e.to_string())
}
