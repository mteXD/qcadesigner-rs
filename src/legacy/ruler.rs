//! Native QCADRuler records. See licenses/UPSTREAM-NOTICES.
use super::{annotations::Bounds, *};

const BOUNDS_KEYS: [&str; 4] = [
    "bounding_box.xWorld",
    "bounding_box.yWorld",
    "bounding_box.cxWorld",
    "bounding_box.cyWorld",
];
const CENTER_KEYS: [&str; 2] = ["x", "y"];
const COLOR_KEYS: [&str; 3] = ["clr.red", "clr.green", "clr.blue"];
pub(super) const DEFAULT_COLOR: [u16; 3] = [0, u16::MAX, u16::MAX];

/// Find only direct fields of the native geometry parent, even when an opaque child
/// has its own bounding box or color.
fn geometry_fields(lines: &[String]) -> impl Iterator<Item = (&str, usize)> {
    let mut stack = Vec::new();
    lines.iter().enumerate().filter_map(move |(i, line)| {
        let line = line.trim();
        if let Some(tag) = line
            .strip_prefix("[TYPE:")
            .and_then(|s| s.strip_suffix(']'))
        {
            stack.push(tag);
        } else if line.starts_with("[#TYPE:") {
            stack.pop();
        } else if stack == ["QCADRuler", "QCADStretchyObject", "QCADDesignObject"] {
            return line.split_once('=').map(|(key, _)| (key, i));
        }
        None
    })
}

pub(super) fn validate(bounds: Bounds) -> Result<()> {
    // A ruler dragged exactly along one axis can have zero thickness in C.
    let ends = [bounds.x + bounds.width, bounds.y + bounds.height];
    if [
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        ends[0],
        ends[1],
    ]
    .into_iter()
    .all(f64::is_finite)
        && bounds.width >= 0.
        && bounds.height >= 0.
        && (bounds.width > 0. || bounds.height > 0.)
        && (bounds.width == 0. || ends[0] > bounds.x)
        && (bounds.height == 0. || ends[1] > bounds.y)
    {
        Ok(())
    } else {
        Err("ruler needs finite bounds and a positive length".into())
    }
}

pub(super) fn parse(lines: &[String]) -> Option<(Bounds, [u16; 3])> {
    let fields: std::collections::HashMap<_, _> = geometry_fields(lines).collect();
    let value = |key| {
        lines[*fields.get(key)?]
            .trim()
            .split_once('=')
            .map(|(_, v)| v.trim())
    };
    let number = |key| value(key)?.parse::<f64>().ok();
    let [x, y, w, h] = BOUNDS_KEYS;
    let bounds = Bounds {
        x: number(x)?,
        y: number(y)?,
        width: number(w)?,
        height: number(h)?,
    };
    validate(bounds).ok()?;
    let rgb = std::array::from_fn(|i| {
        value(COLOR_KEYS[i])
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_COLOR[i])
    });
    Some((bounds, rgb))
}

pub(super) fn serialize(bounds: Bounds, [r, g, b]: [u16; 3]) -> String {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    format!("[TYPE:QCADRuler]\n[TYPE:QCADStretchyObject]\n[TYPE:QCADDesignObject]\nx={}\ny={}\nbSelected=FALSE\nclr.red={r}\nclr.green={g}\nclr.blue={b}\nbounding_box.xWorld={x}\nbounding_box.yWorld={y}\nbounding_box.cxWorld={width}\nbounding_box.cyWorld={height}\n[#TYPE:QCADDesignObject]\n[#TYPE:QCADStretchyObject]\n[#TYPE:QCADRuler]",
        x + width / 2., y + height / 2.)
}

pub(super) fn update(lines: &mut [String], before: Bounds, after: Bounds) -> Result<()> {
    let extents = [after.x, after.y, after.width, after.height];
    let delta = [
        (after.x - before.x) + (after.width - before.width) / 2.,
        (after.y - before.y) + (after.height - before.height) / 2.,
    ];
    let mut replacements = Vec::new();
    for (key, i) in geometry_fields(lines) {
        let (prefix, value) = lines[i].split_once('=').expect("recognized field");
        let new = if let Some(j) = BOUNDS_KEYS.iter().position(|&name| name == key) {
            extents[j]
        } else if let Some(j) = CENTER_KEYS.iter().position(|&name| name == key) {
            if delta[j] == 0. {
                continue;
            }
            value
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("invalid ruler coordinate {key}"))?
                + delta[j]
        } else {
            continue;
        };
        if !new.is_finite() {
            return Err(format!("invalid ruler coordinate {key}"));
        }
        if value.trim().parse::<f64>() != Ok(new) {
            replacements.push((i, format!("{prefix}={new}")));
        }
    }
    for (i, value) in replacements {
        lines[i] = value;
    }
    Ok(())
}
