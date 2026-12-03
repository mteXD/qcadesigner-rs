//! Single-page, browser-printable circuit drawing. Upstream print.c uses visible layers and PostScript.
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

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    pub landscape: bool,
    pub monochrome: bool,
    pub letter: bool,
}

pub fn write_html(
    design: &Design,
    title: &str,
    options: Options,
    mut writer: impl IoWrite,
) -> Result<()> {
    let cells: Vec<_> = design
        .cells
        .iter()
        .filter(|c| design.layers[c.layer].status != 2)
        .collect();
    let annotations: Vec<_> = design
        .annotations()
        .iter()
        .filter(|a| {
            a.visible
                && !matches!(
                    a.kind,
                    AnnotationKind::Substrate { .. } | AnnotationKind::Ruler { .. }
                )
        })
        .collect();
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
    let paper = if options.letter { "letter" } else { "A4" };
    let orientation = if options.landscape {
        "landscape"
    } else {
        "portrait"
    };
    let (w, h) = match (options.letter, options.landscape) {
        (true, true) => (255.4, 179.9),
        (true, false) => (191.9, 243.4),
        (false, true) => (273., 174.),
        (false, false) => (186., 261.),
    };
    let title = escape(title);
    let mut html=format!("<!doctype html>\n<html lang=\"en\"><meta charset=\"utf-8\"><title>{title}</title>\n<style>@page{{size:{paper} {orientation};margin:12mm}}body{{margin:0;color:#191919;font:12pt sans-serif}}h1{{font-size:12pt;line-height:5mm;margin:0 0 3mm;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}}svg{{display:block;max-width:100%;height:auto}}@media print{{svg{{width:{w}mm;height:{h}mm;break-inside:avoid}}}}</style>\n<body><h1>{title}</h1>\n<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"Circuit drawing\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"{} {} {width} {height}\">\n",lo[0]-6.,lo[1]-6.);
    for a in &annotations {
        if let AnnotationKind::ClockRegion { phase } = a.kind {
            let Bounds {
                x,
                y,
                width,
                height,
            } = a.bounds;
            let c = color(phase);
            writeln!(html,"<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"none\" stroke=\"{c}\" stroke-width=\"0.7\" stroke-dasharray=\"2 2\"/><text x=\"{x}\" y=\"{}\" font-size=\"4\" fill=\"{c}\">Phase {phase}</text>",y+4.).unwrap();
        }
    }
    for cell in cells {
        let c = color(cell.clock);
        let (x, y) = (cell.x - cell.width / 2., cell.y - cell.height / 2.);
        writeln!(html,"<g stroke=\"{c}\" stroke-width=\"0.55\"><rect x=\"{x}\" y=\"{y}\" width=\"{}\" height=\"{}\" fill=\"white\"/>",cell.width,cell.height).unwrap();
        for dot in &cell.dots {
            let radius = dot.diameter / 2.;
            let occupied = (dot.charge / 1.602176462e-19).clamp(0., 1.) * radius;
            writeln!(html,"<circle cx=\"{}\" cy=\"{}\" r=\"{radius}\" fill=\"none\"/><circle cx=\"{}\" cy=\"{}\" r=\"{occupied}\" fill=\"{c}\" stroke=\"none\"/>", dot.x,dot.y,dot.x,dot.y).unwrap();
        }
        html.push_str("</g>\n");
        if !cell.label.is_empty() {
            writeln!(
                html,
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
                html,
                "<text x=\"{}\" y=\"{}\" font-size=\"4\" text-anchor=\"middle\">{role}</text>",
                cell.x,
                y + cell.height + 5.
            )
            .unwrap();
        }
    }
    for a in annotations {
        if let AnnotationKind::Label { text, rgb } = &a.kind {
            let [r, g, b] = rgb.map(|v| v >> 8);
            let ink = if options.monochrome || r + g + b > 625 {
                "#191919".into()
            } else {
                format!("#{r:02x}{g:02x}{b:02x}")
            };
            let font = a.bounds.height * 0.8;
            // Fit the drawing label into its saved world-coordinate bounds.
            writeln!(html,"<text x=\"{}\" y=\"{}\" font-size=\"{font}\" fill=\"{ink}\" textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\">{}</text>",a.bounds.x,a.bounds.y+font,a.bounds.width,escape(text)).unwrap();
        }
    }
    html.push_str("</svg></body></html>\n");
    writer
        .write_all(html.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|e| e.to_string())
}
