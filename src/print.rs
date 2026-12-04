//! Browser-printable circuit drawings. Tiling follows the fit and centering math in upstream print.c.
use crate::{
    legacy::{AnnotationKind, Bounds, Design, Function},
    Result,
};
use std::{fmt::Write, io::Write as IoWrite};

const COLORS: [&str; 4] = ["#226449", "#70349a", "#235a9d", "#373737"];

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub landscape: bool,
    pub monochrome: bool,
    pub letter: bool,
    /// Unrotated width and height in millimeters.
    pub custom_paper_mm: Option<[f64; 2]>,
    pub margins: Margins,
    pub tiles: Option<Tiles>,
    /// Zero-based document layer indices. By default, print visible layers.
    pub layers: Option<Vec<usize>>,
}

impl Options {
    pub fn preset_paper_mm(&self) -> [f64; 2] {
        if self.letter {
            [215.9, 279.4]
        } else {
            [210., 297.]
        }
    }

    fn paper(&self) -> Result<([f64; 2], String)> {
        if self.letter && self.custom_paper_mm.is_some() {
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
        let css = if self.custom_paper_mm.is_some() {
            format!("{width}mm {height}mm")
        } else {
            let preset = if self.letter { "letter" } else { "A4" };
            let orientation = if self.landscape {
                "landscape"
            } else {
                "portrait"
            };
            format!("{preset} {orientation}")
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
        const TITLE_BAND_MM: f64 = 12.;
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

fn native_outline_width(view: Bounds, paper_mm: [f64; 2]) -> Option<f64> {
    // print.c defines linewidth in points and both native objects skip it at epsilon.
    let points_per_nm = (paper_mm[0] / view.width).min(paper_mm[1] / view.height) * (72. / 25.4);
    let points = (0.1 * points_per_nm).min(1.);
    (points > 0.1).then(|| points / points_per_nm)
}

fn draw_ruler_outline(
    drawing: &mut String,
    bounds: Bounds,
    rgb: [u16; 3],
    monochrome: bool,
    stroke: f64,
) {
    let Bounds {
        x,
        y,
        width,
        height,
    } = bounds;
    let [r, g, b] = rgb.map(|channel| channel >> 8);
    let ink = if monochrome {
        "#191919".into()
    } else {
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let right = x + width;
    let bottom = y + height;
    let inset = stroke / 2.;
    // Ghostscript paints a hairline when the C ruler's clip is degenerate.
    if width == 0. || height == 0. {
        writeln!(drawing, "<line data-print-object=\"ruler\" x1=\"{x}\" y1=\"{y}\" x2=\"{right}\" y2=\"{bottom}\" stroke=\"{ink}\" stroke-width=\"{inset}\"/>").unwrap();
        return;
    }
    // For a rectangular ruler the clip keeps the inner half of the stroke.
    write!(drawing, "<path data-print-object=\"ruler\" fill=\"{ink}\" fill-rule=\"evenodd\" d=\"M {x} {y} H {right} V {bottom} H {x} Z").unwrap();
    if width > stroke && height > stroke {
        write!(
            drawing,
            " M {} {} H {} V {} H {} Z",
            x + inset,
            y + inset,
            right - inset,
            bottom - inset,
            x + inset
        )
        .unwrap();
    }
    drawing.push_str("\"/>\n");
}

pub fn write_html(
    design: &Design,
    title: &str,
    options: Options,
    mut writer: impl IoWrite,
) -> Result<()> {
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
    let color = |phase| {
        if options.monochrome {
            "#191919"
        } else {
            COLORS[phase]
        }
    };
    let (paper_tenths_mm, paper) = options.paper()?;
    let ([w, h], margins) = options.margins.page_geometry(paper_tenths_mm)?;
    let bounds = Bounds {
        x: lo[0] - 6.,
        y: lo[1] - 6.,
        width,
        height,
    };
    let tiles = options
        .tiles
        .map(|tiles| tiled_views(bounds, [w, h], tiles))
        .transpose()?;
    let view = tiles
        .as_ref()
        .and_then(|tiles| tiles.first())
        .map_or(bounds, |&(_, _, view)| view);
    let outline_width = native_outline_width(view, [w, h]);
    let title = escape(title);
    let mut drawing = String::new();
    for a in &annotations {
        if let (AnnotationKind::Substrate { .. }, Some(stroke)) = (&a.kind, outline_width) {
            let Bounds {
                x,
                y,
                width,
                height,
            } = a.bounds;
            writeln!(drawing, "<rect data-print-object=\"substrate\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"none\" stroke=\"#000\" stroke-width=\"{stroke}\" stroke-linejoin=\"round\"/>").unwrap();
        }
        if let AnnotationKind::ClockRegion { phase } = a.kind {
            let Bounds {
                x,
                y,
                width,
                height,
            } = a.bounds;
            let c = color(phase);
            writeln!(drawing,"<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"none\" stroke=\"{c}\" stroke-width=\"0.7\" stroke-dasharray=\"2 2\"/><text x=\"{x}\" y=\"{}\" font-size=\"4\" fill=\"{c}\">Phase {phase}</text>",y+4.).unwrap();
        }
    }
    for cell in cells {
        let c = color(cell.clock);
        let (x, y) = (cell.x - cell.width / 2., cell.y - cell.height / 2.);
        writeln!(drawing,"<g stroke=\"{c}\" stroke-width=\"0.55\"><rect x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\" fill=\"white\"/>",cell.width,cell.height).unwrap();
        for dot in &cell.dots {
            let radius = dot.diameter / 2.;
            let occupied = (dot.charge / 1.602176462e-19).clamp(0., 1.) * radius;
            writeln!(drawing,"<circle cx=\"{}\" cy=\"{}\" r=\"{radius}\" fill=\"none\"/><circle cx=\"{}\" cy=\"{}\" r=\"{occupied}\" fill=\"{c}\" stroke=\"none\"/>", dot.x,dot.y,dot.x,dot.y).unwrap();
        }
        drawing.push_str("</g>\n");
        if !cell.label.is_empty() {
            writeln!(
                drawing,
                "<text x=\"{}\" y=\"{}\" font-size=\"5\" text-anchor=\"middle\">{}</text>",
                cell.x,
                y - 1.,
                escape(&cell.label)
            )
            .unwrap();
        }
        let role = match cell.function {
            Function::Input => "IN",
            Function::Output => "OUT",
            Function::Fixed => "FIX",
            Function::Normal => "",
        };
        if !role.is_empty() {
            writeln!(
                drawing,
                "<text x=\"{}\" y=\"{}\" font-size=\"4\" text-anchor=\"middle\">{role}</text>",
                cell.x,
                y + cell.height + 5.
            )
            .unwrap();
        }
    }
    for a in annotations {
        if let (AnnotationKind::Ruler { rgb }, Some(stroke)) = (&a.kind, outline_width) {
            draw_ruler_outline(&mut drawing, a.bounds, *rgb, options.monochrome, stroke);
        }
        if let AnnotationKind::Label { text, rgb } = &a.kind {
            let [r, g, b] = rgb.map(|v| v >> 8);
            let ink = if options.monochrome || r + g + b > 625 {
                "#191919".into()
            } else {
                format!("#{r:02x}{g:02x}{b:02x}")
            };
            let font = a.bounds.height * 0.8;
            // Fit the drawing label into its saved world-coordinate bounds.
            writeln!(drawing,"<text x=\"{}\" y=\"{}\" font-size=\"{font}\" fill=\"{ink}\" textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\">{}</text>",a.bounds.x,a.bounds.y+font,a.bounds.width,escape(text)).unwrap();
        }
    }
    let header=format!("<!doctype html>\n<html lang=\"en\"><meta charset=\"utf-8\"><title>{title}</title>\n<style>@page{{size:{paper};margin:{margins}}}body{{margin:0;color:#191919;font:12pt sans-serif}}h1{{font-size:12pt;line-height:5mm;margin:0 0 3mm;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}}svg{{display:block;max-width:100%;height:auto}}@media print{{svg{{width:{w}mm;height:{h}mm;break-inside:avoid}}.print-tile:not(:last-child){{break-after:page}}}}</style>\n<body>\n");
    let mut write = || -> std::io::Result<()> {
        writer.write_all(header.as_bytes())?;
        let mut page = |caption: &str,
                        b: Bounds,
                        tile: Option<(usize, usize)>|
         -> std::io::Result<()> {
            if let Some((column, row)) = tile {
                writeln!(
                    writer,
                    "<section class=\"print-tile\" data-column=\"{}\" data-row=\"{}\">",
                    column + 1,
                    row + 1
                )?;
            }
            writeln!(writer, "<h1>{caption}</h1>")?;
            writeln!(writer,"<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"Circuit drawing\" width=\"{w}mm\" height=\"{h}mm\" overflow=\"hidden\" viewBox=\"{} {} {} {}\">",b.x,b.y,b.width,b.height)?;
            writer.write_all(drawing.as_bytes())?;
            writeln!(writer, "</svg>")?;
            if tile.is_some() {
                writeln!(writer, "</section>")?;
            }
            Ok(())
        };
        if let Some(tiles) = &tiles {
            let total = tiles.len();
            for (n, &(column, row, b)) in tiles.iter().enumerate() {
                let caption = format!(
                    "{title} · Page {}/{} · Column {}, row {}",
                    n + 1,
                    total,
                    column + 1,
                    row + 1
                );
                page(&caption, b, Some((column, row)))?;
            }
        } else {
            page(&title, bounds, None)?;
        }
        writer.write_all(b"</body></html>\n")?;
        writer.flush()
    };
    write().map_err(|e| e.to_string())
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
