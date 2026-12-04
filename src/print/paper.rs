//! Presets from QCADPrintDialog.c. See licenses/UPSTREAM-NOTICES.
use super::POINTS_PER_MM;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaperPreset {
    name: &'static str,
    dimensions_mm: [f64; 2],
}

impl PaperPreset {
    pub fn name(self) -> &'static str {
        self.name
    }

    pub fn dimensions_mm(self) -> [f64; 2] {
        self.dimensions_mm
    }

    // Preserve the port's existing nominal A4 and Letter dimensions.
    pub const A4: Self = Self {
        name: "A4",
        dimensions_mm: [210., 297.],
    };
    pub const LETTER: Self = Self {
        name: "Letter",
        dimensions_mm: [215.9, 279.4],
    };

    const fn points(name: &'static str, width: f64, height: f64) -> Self {
        Self {
            name,
            dimensions_mm: [width / POINTS_PER_MM, height / POINTS_PER_MM],
        }
    }

    pub const ALL: &'static [Self] = &[
        Self::LETTER,
        Self::points("Legal", 612., 1008.),
        Self::points("Ledger", 1224.57, 790.86),
        Self::points("10x14", 720., 1008.),
        Self::points("11x17", 792., 1224.),
        Self::points("A0", 2381.10, 3367.56),
        Self::points("A1", 1683.78, 2381.10),
        Self::points("A2", 1190.55, 1683.78),
        Self::points("A3", 841.89, 1190.55),
        Self::A4,
        Self::points("A5", 419.53, 595.28),
        Self::points("A6", 297.64, 419.53),
        Self::points("A7", 209.76, 297.64),
        Self::points("A8", 147.40, 209.76),
        Self::points("A9", 104.88, 147.40),
        Self::points("A10", 73.70, 104.88),
        Self::points("B0", 2834.65, 4008.19),
        Self::points("B1", 2004.09, 2834.65),
        Self::points("B2", 1417.32, 2004.09),
        Self::points("B3", 997.79, 1417.32),
        Self::points("B4", 708.66, 997.79),
        Self::points("B5", 498.90, 708.66),
        Self::points("B6", 283.46, 498.90),
    ];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputUnit {
    #[default]
    Millimeter,
    Centimeter,
    Inch,
    Point,
}

impl InputUnit {
    pub const ALL: [Self; 4] = [Self::Millimeter, Self::Centimeter, Self::Inch, Self::Point];

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Millimeter => "mm",
            Self::Centimeter => "cm",
            Self::Inch => "in",
            Self::Point => "pt",
        }
    }

    pub fn mm_per_unit(self) -> f64 {
        match self {
            Self::Millimeter => 1.,
            Self::Centimeter => 10.,
            Self::Inch => 25.4,
            Self::Point => 1. / POINTS_PER_MM,
        }
    }
}
