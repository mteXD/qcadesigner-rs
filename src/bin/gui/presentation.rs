//! Legacy presentation only: never infer a simulated state from role or clock.
use eframe::egui::Color32;
use qcadesigner_rs::legacy::Cell;

pub const PHASE_COLORS: [Color32; 4] = [
    Color32::from_rgb(105, 200, 130),
    Color32::from_rgb(188, 125, 230),
    Color32::from_rgb(85, 155, 240),
    Color32::WHITE,
];
pub fn cell_color(cell: &Cell) -> Color32 {
    PHASE_COLORS[cell.clock]
}
/// QCADCell::draw uses charge/QCHARGE as the filled diameter fraction.
/// Invalid/nonphysical charge is unknown, not an invented binary electron.
pub fn occupancy(charge: f64) -> Option<f64> {
    let fraction = charge / 1.602_176_462e-19;
    (fraction.is_finite() && (0.0..=1.000_001).contains(&fraction))
        .then_some(fraction.clamp(0., 1.))
}

/// Paint saved geometry/charge only; simulation results are deliberately separate.
pub fn paint_cell(
    p: &eframe::egui::Painter,
    c: &Cell,
    camera: &super::Camera,
    r: eframe::egui::Rect,
    selected: bool,
) {
    use eframe::egui::{Align2, FontId, Rect, Stroke, StrokeKind, Vec2};
    use qcadesigner_rs::legacy::Function;
    let q = Rect::from_center_size(
        camera.screen(r, c.x, c.y),
        Vec2::new(c.width as f32, c.height as f32) * camera.zoom,
    );
    if !r.intersects(q) {
        return;
    }
    let color = cell_color(c);
    p.rect_filled(q, 1., color.gamma_multiply(0.2));
    p.rect_stroke(
        q,
        1.,
        Stroke::new(
            if selected { 3.0_f32 } else { 1.0_f32 },
            if selected { Color32::YELLOW } else { color },
        ),
        StrokeKind::Inside,
    );
    if q.width() > 7. {
        for dot in &c.dots {
            let pos = camera.screen(r, dot.x, dot.y);
            let radius = dot.diameter as f32 * camera.zoom / 2.;
            p.circle_stroke(pos, radius, Stroke::new(0.8_f32, color));
            if let Some(fraction) = occupancy(dot.charge) {
                if fraction > 0. {
                    p.circle_filled(pos, radius * fraction as f32, color);
                }
            }
        }
        if q.width() > 20. {
            let role = match c.function {
                Function::Input => "IN",
                Function::Output => "OUT",
                Function::Fixed => "FIX",
                Function::Normal => "",
            };
            p.text(
                q.center_bottom() + Vec2::new(0., 2.),
                Align2::CENTER_TOP,
                role,
                FontId::proportional(10.),
                color,
            );
            if !c.label.is_empty() {
                p.text(
                    q.center_top() - Vec2::new(0., 2.),
                    Align2::CENTER_BOTTOM,
                    &c.label,
                    FontId::proportional(12.),
                    Color32::WHITE,
                );
            }
        }
    }
}
