//! Print-ready circuit drawings. Tiling follows the fit and centering math in upstream print.c.
use crate::{
    legacy::{Annotation, AnnotationKind, Bounds, Cell, Design, Function},
    Result,
};
use std::{fmt::Write, io::Write as IoWrite};

const COLORS: [&str; 4] = ["#226449", "#70349a", "#235a9d", "#373737"];

mod paper;
mod postscript;
mod printer;
mod svg;

pub use paper::{InputUnit, PaperPreset};
pub use postscript::write_postscript;
pub use printer::PrinterJob;
pub use svg::write_html;

const TITLE_BAND_MM: f64 = 12.;
const POINTS_PER_MM: f64 = 72. / 25.4;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub landscape: bool,
    pub monochrome: bool,
    /// Select US Letter when no named preset is provided.
    pub letter: bool,
    pub paper_preset: Option<PaperPreset>,
    /// Unrotated width and height in millimeters.
    pub custom_paper_mm: Option<[f64; 2]>,
    pub margins: Margins,
    pub tiles: Option<Tiles>,
    /// Zero-based document layer indices. By default, print visible layers.
    pub layers: Option<Vec<usize>>,
}

impl Options {
    pub fn selected_paper(&self) -> PaperPreset {
        self.paper_preset.unwrap_or(if self.letter {
            PaperPreset::LETTER
        } else {
            PaperPreset::A4
        })
    }

    pub fn preset_paper_mm(&self) -> [f64; 2] {
        self.selected_paper().dimensions_mm()
    }

    fn paper(&self) -> Result<([f64; 2], String)> {
        if self.letter && self.paper_preset.is_none() && self.custom_paper_mm.is_some() {
            return Err("choose either custom paper size or US Letter".into());
        }
        let [mut width, mut height] = self
            .custom_paper_mm
            .unwrap_or_else(|| self.preset_paper_mm());
        // Tenths of a millimeter preserve the exact printable sizes of the presets.
        let valid = |mm: f64| mm > 0. && (mm * 10.).is_finite();
        if !valid(width) || !valid(height) {
            return Err("paper width and height must be positive, finite dimensions in mm".into());
        }
        if self.landscape {
            std::mem::swap(&mut width, &mut height);
        }
        let named_paper = match self.selected_paper().name() {
            "A4" => Some("A4"),
            "Letter" => Some("letter"),
            _ => None,
        };
        let css = if let (None, Some(preset)) = (self.custom_paper_mm, named_paper) {
            let orientation = if self.landscape {
                "landscape"
            } else {
                "portrait"
            };
            format!("{preset} {orientation}")
        } else {
            format!("{width}mm {height}mm")
        };
        Ok(([width * 10., height * 10.], css))
    }
}

/// Distances in millimeters from the edges of the oriented sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Default for Margins {
    fn default() -> Self {
        Self {
            top: 12.,
            right: 12.,
            bottom: 12.,
            left: 12.,
        }
    }
}

impl Margins {
    fn page_geometry(self, paper_tenths_mm: [f64; 2]) -> Result<([f64; 2], String)> {
        let Self {
            top,
            right,
            bottom,
            left,
        } = self;
        if [top, right, bottom, left]
            .iter()
            .any(|margin| !margin.is_finite() || *margin < 0.)
        {
            return Err("print margins must be finite and nonnegative (mm)".into());
        }
        let [width, height] = paper_tenths_mm;
        let width = (width - 10. * (left + right)) / 10.;
        let height = (height - 10. * (top + bottom + TITLE_BAND_MM)) / 10.;
        if width <= 0. || height <= 0. {
            return Err("print margins leave no drawing area on the selected paper after reserving 12 mm for the title".into());
        }
        let css = if self == Self::default() {
            "12mm".into()
        } else {
            format!("{top}mm {right}mm {bottom}mm {left}mm")
        };
        Ok(([width, height], css))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOrder {
    Across,
    Down,
}

#[derive(Debug, Clone, Copy)]
pub enum TileSizing {
    Fit { columns: usize, rows: usize },
    Fixed { mm_per_nm: f64 },
}

#[derive(Debug, Clone, Copy)]
pub struct Tiles {
    pub sizing: TileSizing,
    pub center: bool,
    pub order: PageOrder,
}

pub const MAX_TILED_PAGES: usize = 64;

fn fixed_page_count(coverage: f64) -> Result<usize> {
    // The pinned C print dialog exempts rounding noise just above an integer.
    const CEIL_EXCEPTION_EPSILON: f64 = 1e-10;
    let floor = coverage.floor();
    let pages = if coverage - floor <= CEIL_EXCEPTION_EPSILON {
        floor
    } else {
        coverage.ceil()
    };
    if !pages.is_finite() || pages > MAX_TILED_PAGES as f64 {
        return Err(format!(
            "fixed scale exceeds the {MAX_TILED_PAGES}-sheet limit"
        ));
    }
    Ok(pages.max(1.) as usize)
}

fn tiled_views(
    bounds: Bounds,
    paper: [f64; 2],
    tiles: Tiles,
) -> Result<Vec<(usize, usize, Bounds)>> {
    let (columns, rows, scale) = match tiles.sizing {
        TileSizing::Fit { columns, rows } => {
            let scale = (paper[0] * columns as f64 / bounds.width)
                .min(paper[1] * rows as f64 / bounds.height);
            (columns, rows, scale)
        }
        TileSizing::Fixed { mm_per_nm } => {
            if !mm_per_nm.is_finite() || mm_per_nm <= 0. {
                return Err("print scale must be positive and finite (mm per nm)".into());
            }
            let counts = [
                fixed_page_count(bounds.width * mm_per_nm / paper[0])?,
                fixed_page_count(bounds.height * mm_per_nm / paper[1])?,
            ];
            (counts[0], counts[1], mm_per_nm)
        }
    };
    let count = columns
        .checked_mul(rows)
        .filter(|&n| (1..=MAX_TILED_PAGES).contains(&n))
        .ok_or_else(|| format!("page grid must contain 1–{MAX_TILED_PAGES} sheets"))?;
    let tile_width = paper[0] / scale;
    let tile_height = paper[1] / scale;
    let excess_x = (tile_width * columns as f64 - bounds.width).max(0.);
    let excess_y = (tile_height * rows as f64 - bounds.height).max(0.);
    let origin_x = if tiles.center {
        bounds.x - excess_x / 2.
    } else {
        bounds.x
    };
    let origin_y = if tiles.center {
        bounds.y - excess_y / 2.
    } else {
        bounds.y
    };
    let mut views = Vec::with_capacity(count);
    for index in 0..count {
        let (column, row) = match tiles.order {
            PageOrder::Across => (index % columns, index / columns),
            PageOrder::Down => (index / rows, index % rows),
        };
        let x = origin_x + tile_width * column as f64;
        let y = origin_y + tile_height * row as f64;
        if ![x, y, x + tile_width, y + tile_height]
            .into_iter()
            .all(f64::is_finite)
            || x + tile_width <= x
            || y + tile_height <= y
        {
            return Err("page grid exceeds printable coordinate range".into());
        }
        views.push((
            column,
            row,
            Bounds {
                x,
                y,
                width: tile_width,
                height: tile_height,
            },
        ));
    }
    Ok(views)
}

fn view_scale(view: Bounds, area_mm: [f64; 2]) -> f64 {
    (area_mm[0] / view.width).min(area_mm[1] / view.height)
}

fn native_outline_width(view: Bounds, paper_mm: [f64; 2]) -> Option<f64> {
    // print.c defines linewidth in points and both native objects skip it at epsilon.
    let points_per_nm = view_scale(view, paper_mm) * POINTS_PER_MM;
    let points = (0.1 * points_per_nm).min(1.);
    (points > 0.1).then(|| points / points_per_nm)
}

#[derive(Clone, Copy)]
struct Page {
    view: Bounds,
    tile: Option<(usize, usize)>,
}

impl Page {
    fn caption(self, title: &str, index: usize, total: usize) -> String {
        match self.tile {
            Some((column, row)) => format!(
                "{title} · Page {}/{} · Column {}, row {}",
                index + 1,
                total,
                column + 1,
                row + 1
            ),
            None => title.into(),
        }
    }
}

struct Layout<'a> {
    cells: Vec<&'a Cell>,
    annotations: Vec<&'a Annotation>,
    paper_mm: [f64; 2],
    area_mm: [f64; 2],
    paper_css: String,
    margins_css: String,
    pages: Vec<Page>,
}

fn layout<'a>(design: &'a Design, options: &Options) -> Result<Layout<'a>> {
    let selected = options
        .layers
        .as_ref()
        .map(|layers| {
            let mut included = vec![false; design.document_layers().len()];
            for &layer in layers {
                let Some(entry) = included.get_mut(layer) else {
                    return Err(format!("unknown print layer {}", layer.saturating_add(1)));
                };
                *entry = true;
            }
            Ok(included)
        })
        .transpose()?;
    let cells: Vec<_> = design
        .cells
        .iter()
        .filter(|c| match &selected {
            Some(included) => included[design.cell_document_layer(c)],
            None => design.layers[c.layer].status != 2,
        })
        .collect();
    let annotations: Vec<_> = design
        .annotations()
        .iter()
        .filter(|a| match &selected {
            Some(included) => included[design.annotation_document_layer(a)],
            None => a.visible,
        })
        .collect();
    if selected.is_some() && cells.is_empty() && annotations.is_empty() {
        return Err("the selected print layers contain no printable objects".into());
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut include = |bounds: Bounds| {
        lo[0] = lo[0].min(bounds.x);
        lo[1] = lo[1].min(bounds.y);
        hi[0] = hi[0].max(bounds.x + bounds.width);
        hi[1] = hi[1].max(bounds.y + bounds.height);
    };
    for cell in &cells {
        let label_width = cell.label.chars().count() as f64 * 4.2;
        let width = cell.width.max(label_width);
        include(Bounds {
            x: cell.x - width / 2.,
            y: cell.y - cell.height / 2. - 9.,
            width,
            height: cell.height + 18.,
        });
        for dot in &cell.dots {
            include(Bounds {
                x: dot.x - dot.diameter / 2.,
                y: dot.y - dot.diameter / 2.,
                width: dot.diameter,
                height: dot.diameter,
            });
        }
    }
    for a in &annotations {
        include(a.bounds);
    }
    let [width, height] = [hi[0] - lo[0] + 12., hi[1] - lo[1] + 12.];
    if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
        return Err("nothing with finite visible bounds to print".into());
    }
    let (paper_tenths_mm, paper) = options.paper()?;
    let ([w, h], margins) = options.margins.page_geometry(paper_tenths_mm)?;
    let bounds = Bounds {
        x: lo[0] - 6.,
        y: lo[1] - 6.,
        width,
        height,
    };
    let pages = match options.tiles {
        Some(tiles) => tiled_views(bounds, [w, h], tiles)?
            .into_iter()
            .map(|(column, row, view)| Page {
                view,
                tile: Some((column, row)),
            })
            .collect(),
        None => vec![Page {
            view: bounds,
            tile: None,
        }],
    };
    Ok(Layout {
        cells,
        annotations,
        paper_mm: paper_tenths_mm.map(|size| size / 10.),
        area_mm: [w, h],
        paper_css: paper,
        margins_css: margins,
        pages,
    })
}

struct Dot {
    x: f64,
    y: f64,
    radius: f64,
    occupied: f64,
}

enum TextStyle<'a> {
    Centered,
    Left(&'a str),
    Fitted { ink: &'a str, width: f64 },
}

struct Edges {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

enum Ruler {
    Line {
        from: [f64; 2],
        to: [f64; 2],
        width: f64,
    },
    Outline {
        outer: Edges,
        inner: Option<Edges>,
    },
}

enum Outline<'a> {
    Substrate(f64),
    Clock(&'a str),
}

trait Drawing {
    fn outline(&mut self, bounds: Bounds, style: Outline<'_>);
    fn cell(&mut self, bounds: Bounds, ink: &str, dots: impl Iterator<Item = Dot>);
    fn ruler(&mut self, ruler: Ruler, ink: &str);
    fn text(&mut self, at: [f64; 2], text: &str, size: f64, style: TextStyle<'_>);
}

fn ruler_shape(bounds: Bounds, stroke: f64) -> Ruler {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    let right = x + width;
    let bottom = y + height;
    let inset = stroke / 2.;
    // Ghostscript paints a hairline when the C ruler's clip is degenerate.
    if width == 0. || height == 0. {
        return Ruler::Line {
            from: [x, y],
            to: [right, bottom],
            width: inset,
        };
    }
    // For a rectangular ruler the clip keeps the inner half of the stroke.
    Ruler::Outline {
        outer: Edges {
            left: x,
            top: y,
            right,
            bottom,
        },
        inner: (width > stroke && height > stroke).then_some(Edges {
            left: x + inset,
            top: y + inset,
            right: right - inset,
            bottom: bottom - inset,
        }),
    }
}

fn draw(layout: &Layout<'_>, monochrome: bool, drawing: &mut impl Drawing) {
    let outline_width = native_outline_width(layout.pages[0].view, layout.area_mm);
    let color = |phase| if monochrome { "#191919" } else { COLORS[phase] };
    for a in &layout.annotations {
        match (&a.kind, outline_width) {
            (AnnotationKind::Substrate { .. }, Some(stroke)) => {
                drawing.outline(a.bounds, Outline::Substrate(stroke));
            }
            (AnnotationKind::ClockRegion { phase }, _) => {
                let ink = color(*phase);
                drawing.outline(a.bounds, Outline::Clock(ink));
                drawing.text(
                    [a.bounds.x, a.bounds.y + 4.],
                    &format!("Phase {phase}"),
                    4.,
                    TextStyle::Left(ink),
                );
            }
            _ => {}
        }
    }
    for cell in &layout.cells {
        let y = cell.y - cell.height / 2.;
        let bounds = Bounds {
            x: cell.x - cell.width / 2.,
            y,
            width: cell.width,
            height: cell.height,
        };
        let dots = cell.dots.iter().map(|dot| {
            let radius = dot.diameter / 2.;
            Dot {
                x: dot.x,
                y: dot.y,
                radius,
                occupied: (dot.charge / 1.602176462e-19).clamp(0., 1.) * radius,
            }
        });
        drawing.cell(bounds, color(cell.clock), dots);
        if !cell.label.is_empty() {
            drawing.text([cell.x, y - 1.], &cell.label, 5., TextStyle::Centered);
        }
        let role = match cell.function {
            Function::Input => "IN",
            Function::Output => "OUT",
            Function::Fixed => "FIX",
            Function::Normal => "",
        };
        if !role.is_empty() {
            drawing.text(
                [cell.x, y + cell.height + 5.],
                role,
                4.,
                TextStyle::Centered,
            );
        }
    }
    for a in &layout.annotations {
        match (&a.kind, outline_width) {
            (AnnotationKind::Ruler { rgb }, Some(stroke)) => {
                let [r, g, b] = rgb.map(|v| v >> 8);
                let ink = if monochrome {
                    "#191919".into()
                } else {
                    format!("#{r:02x}{g:02x}{b:02x}")
                };
                drawing.ruler(ruler_shape(a.bounds, stroke), &ink);
            }
            (AnnotationKind::Label { text, rgb }, _) => {
                let [r, g, b] = rgb.map(|v| v >> 8);
                let ink = if monochrome || r + g + b > 625 {
                    "#191919".into()
                } else {
                    format!("#{r:02x}{g:02x}{b:02x}")
                };
                let font = a.bounds.height * 0.8;
                // Fit the drawing label into its saved world-coordinate bounds.
                drawing.text(
                    [a.bounds.x, a.bounds.y + font],
                    text,
                    font,
                    TextStyle::Fitted {
                        ink: &ink,
                        width: a.bounds.width,
                    },
                );
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_uses_one_scale_and_centers_the_whole_sheet_grid() {
        let design = Bounds {
            x: -20.,
            y: 10.,
            width: 900.,
            height: 100.,
        };
        let tiles = Tiles {
            sizing: TileSizing::Fit {
                columns: 3,
                rows: 2,
            },
            center: true,
            order: PageOrder::Across,
        };
        let views = tiled_views(design, [180., 240.], tiles).unwrap();
        let tile = views[0].2;
        assert_eq!(
            (tile.x, tile.y, tile.width, tile.height),
            (-20., -340., 300., 400.)
        );
        assert_eq!((views[3].0, views[3].1), (0, 1));
        assert_eq!(views[3].2.y, 60.);
        assert_eq!(views[5].2.x, 580.);
        assert_eq!(views[5].2.y, 60.);
    }

    #[test]
    fn fixed_scale_uses_ceiling_except_for_boundary_rounding() {
        assert_eq!(fixed_page_count(3.).unwrap(), 3);
        assert_eq!(fixed_page_count(3. + 5e-11).unwrap(), 3);
        assert_eq!(fixed_page_count(3. + 2e-10).unwrap(), 4);
        assert_eq!(fixed_page_count(0.2).unwrap(), 1);
        assert_eq!(fixed_page_count(1e-12).unwrap(), 1);
        assert!(fixed_page_count(f64::INFINITY).is_err());
        assert!(fixed_page_count(65.).is_err());
    }
}
