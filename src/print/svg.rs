use super::*;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Default)]
struct Svg(String);

impl Drawing for Svg {
    fn outline(&mut self, b: Bounds, style: Outline<'_>) {
        let Bounds {
            x,
            y,
            width,
            height,
        } = b;
        match style {
            Outline::Substrate(stroke) => {
                writeln!(self.0, "<rect data-print-object=\"substrate\" x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"none\" stroke=\"#000\" stroke-width=\"{stroke}\" stroke-linejoin=\"round\"/>").unwrap();
            }
            Outline::Clock(ink) => {
                write!(self.0, "<rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"0.7\" stroke-dasharray=\"2 2\"/>").unwrap();
            }
        }
    }

    fn cell(&mut self, b: Bounds, ink: &str, dots: impl Iterator<Item = Dot>) {
        let Bounds {
            x,
            y,
            width,
            height,
        } = b;
        writeln!(self.0, "<g stroke=\"{ink}\" stroke-width=\"0.55\"><rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" fill=\"white\"/>").unwrap();
        for Dot {
            x,
            y,
            radius,
            occupied,
        } in dots
        {
            writeln!(self.0, "<circle cx=\"{x}\" cy=\"{y}\" r=\"{radius}\" fill=\"none\"/><circle cx=\"{x}\" cy=\"{y}\" r=\"{occupied}\" fill=\"{ink}\" stroke=\"none\"/>").unwrap();
        }
        self.0.push_str("</g>\n");
    }

    fn ruler(&mut self, ruler: Ruler, ink: &str) {
        match ruler {
            Ruler::Line {
                from: [x, y],
                to: [right, bottom],
                width,
            } => {
                writeln!(self.0, "<line data-print-object=\"ruler\" x1=\"{x}\" y1=\"{y}\" x2=\"{right}\" y2=\"{bottom}\" stroke=\"{ink}\" stroke-width=\"{width}\"/>").unwrap();
            }
            Ruler::Outline { outer, inner } => {
                write!(
                    self.0,
                    "<path data-print-object=\"ruler\" fill=\"{ink}\" fill-rule=\"evenodd\" d=\""
                )
                .unwrap();
                for (
                    index,
                    Edges {
                        left,
                        top,
                        right,
                        bottom,
                    },
                ) in [Some(outer), inner].into_iter().flatten().enumerate()
                {
                    if index != 0 {
                        self.0.push(' ');
                    }
                    write!(self.0, "M {left} {top} H {right} V {bottom} H {left} Z").unwrap();
                }
                self.0.push_str("\"/>\n");
            }
        }
    }

    fn text(&mut self, [x, y]: [f64; 2], text: &str, size: f64, style: TextStyle<'_>) {
        let text = escape(text);
        let attributes = match style {
            TextStyle::Centered => "text-anchor=\"middle\"".into(),
            TextStyle::Left(ink) => format!("fill=\"{ink}\""),
            TextStyle::Fitted { ink, width } => {
                format!("fill=\"{ink}\" textLength=\"{width}\" lengthAdjust=\"spacingAndGlyphs\"")
            }
        };
        writeln!(
            self.0,
            "<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\" {attributes}>{text}</text>"
        )
        .unwrap();
    }
}

pub fn write_html(
    design: &Design,
    title: &str,
    options: Options,
    mut writer: impl IoWrite,
) -> Result<()> {
    let layout = layout(design, &options)?;
    let [w, h] = layout.area_mm;
    let paper = &layout.paper_css;
    let margins = &layout.margins_css;
    let mut drawing = Svg::default();
    draw(&layout, options.monochrome, &mut drawing);

    let escaped_title = escape(title);
    let header=format!("<!doctype html>\n<html lang=\"en\"><meta charset=\"utf-8\"><title>{escaped_title}</title>\n<style>@page{{size:{paper};margin:{margins}}}body{{margin:0;color:#191919;font:12pt sans-serif}}h1{{font-size:12pt;line-height:5mm;margin:0 0 3mm;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}}svg{{display:block;max-width:100%;height:auto}}@media print{{svg{{width:{w}mm;height:{h}mm;break-inside:avoid}}.print-tile:not(:last-child){{break-after:page}}}}</style>\n<body>\n");
    let mut export = || -> std::io::Result<()> {
        writer.write_all(header.as_bytes())?;
        for (index, page) in layout.pages.iter().enumerate() {
            if let Some((column, row)) = page.tile {
                writeln!(
                    writer,
                    "<section class=\"print-tile\" data-column=\"{}\" data-row=\"{}\">",
                    column + 1,
                    row + 1
                )?;
            }
            let caption = escape(&page.caption(title, index, layout.pages.len()));
            writeln!(writer, "<h1>{caption}</h1>")?;
            let b = page.view;
            writeln!(writer,"<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" aria-label=\"Circuit drawing\" width=\"{w}mm\" height=\"{h}mm\" overflow=\"hidden\" viewBox=\"{} {} {} {}\">",b.x,b.y,b.width,b.height)?;
            writer.write_all(drawing.0.as_bytes())?;
            writeln!(writer, "</svg>")?;
            if page.tile.is_some() {
                writeln!(writer, "</section>")?;
            }
        }
        writer.write_all(b"</body></html>\n")?;
        writer.flush()
    };
    export().map_err(|e| e.to_string())
}
