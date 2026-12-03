//! QCADSubstrate and its serialized parent records. See licenses/UPSTREAM-NOTICES.
use super::{annotations::Bounds, *};

const GEOMETRY: [&str; 4] = [
    "bounding_box.xWorld",
    "bounding_box.yWorld",
    "bounding_box.cxWorld",
    "bounding_box.cyWorld",
];

pub(super) fn grid_spacing(lines: &[String]) -> Option<f64> {
    let fields = substrate_fields(lines);
    let spacing: f64 = lines[*fields.get("grid_spacing")?]
        .trim()
        .split_once('=')?
        .1
        .parse()
        .ok()?;
    spacing.is_finite().then_some(spacing)
}

/// Fields from the substrate itself and its native geometry parent. Skip opaque children.
fn substrate_fields(lines: &[String]) -> std::collections::HashMap<&str, usize> {
    let mut stack = Vec::new();
    let mut fields = std::collections::HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim();
        if let Some(tag) = line
            .strip_prefix("[TYPE:")
            .and_then(|s| s.strip_suffix(']'))
        {
            stack.push(tag);
        } else if line.starts_with("[#TYPE:") {
            stack.pop();
        } else if let Some((key, _)) = line.split_once('=') {
            let substrate = ["QCADSubstrate"];
            let geometry = ["QCADSubstrate", "QCADStretchyObject", "QCADDesignObject"];
            if (stack == substrate && key == "grid_spacing")
                || (stack == geometry && (GEOMETRY.contains(&key) || matches!(key, "x" | "y")))
            {
                fields.entry(key).or_insert(index);
            }
        }
    }
    fields
}

pub(super) fn parse_geometry(lines: &[String]) -> Option<Bounds> {
    let fields = substrate_fields(lines);
    let coordinate = |index: usize| {
        lines[*fields.get(GEOMETRY[index])?]
            .trim()
            .split_once('=')?
            .1
            .parse()
            .ok()
    };
    let bounds = Bounds {
        x: coordinate(0)?,
        y: coordinate(1)?,
        width: coordinate(2)?,
        height: coordinate(3)?,
    };
    bounds.validate().ok()?;
    Some(bounds)
}

pub(super) fn validate_spacing(spacing: f64) -> Result<()> {
    if (1.0..=100.0).contains(&spacing) {
        Ok(())
    } else {
        Err("substrate grid spacing must be between 1 and 100 nm".into())
    }
}

pub(super) fn serialize(bounds: Bounds, spacing: f64) -> String {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    format!(
        "[TYPE:QCADSubstrate]\n[TYPE:QCADStretchyObject]\n[TYPE:QCADDesignObject]\nx={}\ny={}\nbSelected=FALSE\nclr.red=65535\nclr.green=65535\nclr.blue=65535\nbounding_box.xWorld={x}\nbounding_box.yWorld={y}\nbounding_box.cxWorld={width}\nbounding_box.cyWorld={height}\n[#TYPE:QCADDesignObject]\n[#TYPE:QCADStretchyObject]\ngrid_spacing={spacing}\n[#TYPE:QCADSubstrate]",
        x + width / 2.,
        y + height / 2.,
    )
}

pub(super) fn update(
    lines: &mut [String],
    before: Bounds,
    after: Bounds,
    spacing: f64,
) -> Result<()> {
    let fields: Vec<_> = substrate_fields(lines)
        .into_iter()
        .map(|(name, index)| (name.to_owned(), index))
        .collect();
    for (name, index) in fields {
        let (key, original) = lines[index].split_once('=').expect("recognized property");
        let original_value: f64 = original
            .trim()
            .parse()
            .map_err(|_| format!("invalid substrate property {name}"))?;
        let value = match name.as_str() {
            "bounding_box.xWorld" => after.x,
            "bounding_box.yWorld" => after.y,
            "bounding_box.cxWorld" => after.width,
            "bounding_box.cyWorld" => after.height,
            "x" => original_value + (after.x - before.x) + (after.width - before.width) / 2.,
            "y" => original_value + (after.y - before.y) + (after.height - before.height) / 2.,
            "grid_spacing" => spacing,
            _ => unreachable!(),
        };
        if !value.is_finite() {
            return Err(format!("substrate property {name} overflows"));
        }
        if value != original_value {
            lines[index] = format!("{key}={value}");
        }
    }
    Ok(())
}
