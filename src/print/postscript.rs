use super::*;

#[derive(Default)]
struct PostScript(String);

fn literal(text: &str) -> String {
    // Hex strings keep control characters and delimiters out of the program.
    let mut hex = String::from("<");
    for c in text.chars() {
        let byte = match c {
            ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
            '\t' | '\r' | '\n' => b' ',
            _ => b'?',
        };
        write!(hex, "{byte:02x}").unwrap();
    }
    hex.push('>');
    hex
}

impl PostScript {
    fn ink(&mut self, ink: &str) {
        let channel = |i| f64::from(u8::from_str_radix(&ink[i..i + 2], 16).unwrap()) / 255.;
        writeln!(
            self.0,
            "{} {} {} setrgbcolor",
            channel(1),
            channel(3),
            channel(5)
        )
        .unwrap();
    }
}

impl Drawing for PostScript {
    fn outline(&mut self, b: Bounds, style: Outline<'_>) {
        self.0.push_str("gsave\n");
        let width = match style {
            Outline::Substrate(stroke) => {
                self.0.push_str("0 setgray 1 setlinejoin\n");
                stroke
            }
            Outline::Clock(ink) => {
                self.ink(ink);
                self.0.push_str("[2 2] 0 setdash\n");
                0.7
            }
        };
        writeln!(
            self.0,
            "{width} setlinewidth {} {} {} {} rectstroke grestore",
            b.x, b.y, b.width, b.height
        )
        .unwrap();
    }

    fn cell(&mut self, b: Bounds, ink: &str, dots: impl Iterator<Item = Dot>) {
        writeln!(
            self.0,
            "gsave 1 setgray {} {} {} {} rectfill",
            b.x, b.y, b.width, b.height
        )
        .unwrap();
        self.ink(ink);
        writeln!(
            self.0,
            "0.55 setlinewidth {} {} {} {} rectstroke",
            b.x, b.y, b.width, b.height
        )
        .unwrap();
        for Dot {
            x,
            y,
            radius,
            occupied,
        } in dots
        {
            writeln!(self.0, "newpath {x} {y} {radius} 0 360 arc stroke").unwrap();
            if occupied > 0. {
                writeln!(self.0, "newpath {x} {y} {occupied} 0 360 arc fill").unwrap();
            }
        }
        self.0.push_str("grestore\n");
    }

    fn ruler(&mut self, ruler: Ruler, ink: &str) {
        self.0.push_str("gsave\n");
        self.ink(ink);
        match ruler {
            Ruler::Line {
                from: [x, y],
                to: [right, bottom],
                width,
            } => {
                writeln!(
                    self.0,
                    "{width} setlinewidth newpath {x} {y} moveto {right} {bottom} lineto stroke"
                )
                .unwrap();
            }
            Ruler::Outline { outer, inner } => {
                self.0.push_str("newpath\n");
                for Edges {
                    left,
                    top,
                    right,
                    bottom,
                } in [Some(outer), inner].into_iter().flatten()
                {
                    writeln!(self.0, "{left} {top} moveto {right} {top} lineto {right} {bottom} lineto {left} {bottom} lineto closepath").unwrap();
                }
                self.0.push_str("eofill\n");
            }
        }
        self.0.push_str("grestore\n");
    }

    fn text(&mut self, [x, y]: [f64; 2], text: &str, size: f64, style: TextStyle<'_>) {
        if text.is_empty() {
            return;
        }
        // Flip the glyphs upright after the page transform switches to Y down.
        writeln!(
            self.0,
            "gsave {x} {y} translate 1 -1 scale /QCAPrintFont findfont {size} scalefont setfont"
        )
        .unwrap();
        if let TextStyle::Left(ink) | TextStyle::Fitted { ink, .. } = style {
            self.ink(ink);
        }
        let string = literal(text);
        match style {
            TextStyle::Centered => {
                writeln!(self.0, "{string} dup stringwidth pop -2 div 0 moveto show")
            }
            TextStyle::Left(_) => writeln!(self.0, "0 0 moveto {string} show"),
            TextStyle::Fitted { width, .. } => writeln!(
                self.0,
                "{string} dup stringwidth pop {width} exch div 1 scale 0 0 moveto show"
            ),
        }
        .unwrap();
        self.0.push_str("grestore\n");
    }
}

pub fn write_postscript(
    design: &Design,
    title: &str,
    options: Options,
    mut writer: impl IoWrite,
) -> Result<()> {
    let layout = layout(design, &options)?;
    let [width, height] = layout.paper_mm.map(|size| size * POINTS_PER_MM);
    let [w, h] = layout.area_mm.map(|size| size * POINTS_PER_MM);
    let left = options.margins.left * POINTS_PER_MM;
    let bottom = options.margins.bottom * POINTS_PER_MM;
    let top = height - options.margins.top * POINTS_PER_MM;
    // The browser layout reserves 8 mm before the drawing and 4 mm of headroom below it.
    let drawing_top = top - (TITLE_BAND_MM - 4.) * POINTS_PER_MM;
    let count = layout.pages.len();
    let mut drawing = PostScript::default();
    draw(&layout, options.monochrome, &mut drawing);

    let mut export = || -> std::io::Result<()> {
        writeln!(
            writer,
            "%!PS-Adobe-3.0\n%%Creator: QCADesigner-RS\n%%LanguageLevel: 2\n%%Pages: {count}"
        )?;
        writeln!(
            writer,
            "%%BoundingBox: 0 0 {} {}\n%%HiResBoundingBox: 0 0 {width} {height}\n%%EndComments",
            width.ceil(),
            height.ceil()
        )?;
        writer.write_all(b"%%BeginProlog\n/Helvetica findfont dup length dict begin\n{1 index /FID ne {def} {pop pop} ifelse} forall\n/Encoding ISOLatin1Encoding def currentdict end\n/QCAPrintFont exch definefont pop\n%%EndProlog\n")?;
        writeln!(
            writer,
            "%%BeginSetup\n<< /PageSize [{width} {height}] >> setpagedevice\n%%EndSetup"
        )?;
        for (index, page) in layout.pages.iter().enumerate() {
            let number = index + 1;
            writeln!(writer, "%%Page: {number} {number}")?;
            let caption = literal(&page.caption(title, index, count));
            writeln!(writer, "gsave {left} {drawing_top} {w} {} rectclip\n/QCAPrintFont findfont 12 scalefont setfont\n{left} {} moveto {caption} show grestore",
                top - drawing_top, top - 4. * POINTS_PER_MM)?;
            let view = page.view;
            let scale = view_scale(view, layout.area_mm) * POINTS_PER_MM;
            let x = left + (w - view.width * scale) / 2.;
            let y = drawing_top - (h - view.height * scale) / 2.;
            writeln!(writer, "gsave {left} {} {w} {h} rectclip\n{x} {y} translate {scale} {} scale\n{} {} translate",
                bottom + 4. * POINTS_PER_MM, -scale, -view.x, -view.y)?;
            writer.write_all(drawing.0.as_bytes())?;
            writer.write_all(b"grestore\nshowpage\n%%PageTrailer\n")?;
        }
        writer.write_all(b"%%Trailer\n%%EOF\n")?;
        writer.flush()
    };
    export().map_err(|error| error.to_string())
}
