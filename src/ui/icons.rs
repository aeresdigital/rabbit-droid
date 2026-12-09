//! Ícones vetoriais desenhados com o painter (sem fontes de ícones nem imagens embutidas).

use eframe::egui::{self, Color32, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Power,
    VolUp,
    VolDown,
    RotateLeft,
    RotateRight,
    Back,
    Home,
    Overview,
    Camera,
    Install,
    Tools,
    Terminal,
    Grid,
    More,
    Stop,
    Refresh,
}

/// Pontos de um arco na grade lógica (ângulos em graus, eixo Y para baixo).
fn arc(cx: f32, cy: f32, r: f32, from_deg: f32, to_deg: f32) -> Vec<(f32, f32)> {
    let steps = 24;
    (0..=steps)
        .map(|i| {
            let a = (from_deg + (to_deg - from_deg) * i as f32 / steps as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// Desenha `icon` dentro de `rect`, numa grade lógica de 20×20.
pub fn paint(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let u = s / 20.0;
    let c = rect.center();
    let pt = |x: f32, y: f32| pos2(c.x + (x - 10.0) * u, c.y + (y - 10.0) * u);
    let st = Stroke::new((1.7 * u).max(1.2), color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let speaker = || {
        closed(&[(3.0, 8.0), (6.0, 8.0), (10.0, 4.5), (10.0, 15.5), (6.0, 12.0), (3.0, 12.0)]);
    };
    let rotate = |mirror: bool| {
        let m = |x: f32| if mirror { 20.0 - x } else { x };
        // Arco de ~295° terminando numa seta em "L" (como o ícone clássico de girar).
        let mut pts = arc(10.4, 10.4, 6.2, 160.0, -135.0);
        pts.push((2.4, 9.4));
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(m(x), y)).collect(), st));
        p.add(Shape::line(vec![pt(m(2.4), 4.6), pt(m(2.4), 9.4), pt(m(7.2), 9.4)], st));
    };
    match icon {
        Icon::Power => {
            p.add(Shape::line(arc(10.0, 10.8, 6.0, -55.0, 235.0).iter().map(|&(x, y)| pt(x, y)).collect(), st));
            line(&[(10.0, 3.2), (10.0, 10.0)]);
        }
        Icon::VolUp => {
            speaker();
            line(&[(13.0, 10.0), (18.0, 10.0)]);
            line(&[(15.5, 7.5), (15.5, 12.5)]);
        }
        Icon::VolDown => {
            speaker();
            line(&[(13.0, 10.0), (18.0, 10.0)]);
        }
        Icon::RotateLeft => rotate(false),
        Icon::RotateRight => rotate(true),
        Icon::Back => closed(&[(13.5, 4.5), (5.5, 10.0), (13.5, 15.5)]),
        Icon::Home => {
            p.circle_stroke(pt(10.0, 10.0), 5.6 * u, st);
        }
        Icon::Overview => {
            p.rect_stroke(Rect::from_min_max(pt(4.8, 4.8), pt(15.2, 15.2)), 2.0 * u, st, StrokeKind::Middle);
        }
        Icon::Camera => {
            p.rect_stroke(Rect::from_min_max(pt(2.8, 6.2), pt(17.2, 15.8)), 2.0 * u, st, StrokeKind::Middle);
            p.circle_stroke(pt(10.0, 11.0), 2.7 * u, st);
            line(&[(7.3, 6.2), (8.4, 4.2), (11.6, 4.2), (12.7, 6.2)]);
        }
        Icon::Install => {
            line(&[(10.0, 3.0), (10.0, 12.0)]);
            line(&[(6.4, 8.6), (10.0, 12.2), (13.6, 8.6)]);
            line(&[(4.0, 13.2), (4.0, 16.4), (16.0, 16.4), (16.0, 13.2)]);
        }
        Icon::Tools => {
            for (y, k) in [(5.0, 7.0), (10.0, 13.0), (15.0, 8.0)] {
                line(&[(3.0, y), (17.0, y)]);
                p.circle_filled(pt(k, y), 2.1 * u, color);
            }
        }
        Icon::Terminal => {
            p.rect_stroke(Rect::from_min_max(pt(2.5, 4.0), pt(17.5, 16.0)), 2.0 * u, st, StrokeKind::Middle);
            line(&[(5.6, 7.8), (8.2, 10.0), (5.6, 12.2)]);
            line(&[(9.8, 12.6), (13.8, 12.6)]);
        }
        Icon::Grid => {
            for (x, y) in [(4.0, 4.0), (11.2, 4.0), (4.0, 11.2), (11.2, 11.2)] {
                p.rect_stroke(Rect::from_min_max(pt(x, y), pt(x + 4.8, y + 4.8)), 1.2 * u, st, StrokeKind::Middle);
            }
        }
        Icon::More => {
            for x in [4.5, 10.0, 15.5] {
                p.circle_filled(pt(x, 10.0), 1.5 * u, color);
            }
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(pt(5.8, 5.8), pt(14.2, 14.2)), 1.6 * u, color);
        }
        Icon::Refresh => {
            p.add(Shape::line(arc(10.0, 10.0, 6.0, -30.0, 250.0).iter().map(|&(x, y)| pt(x, y)).collect(), st));
            line(&[(11.6, 3.2), (15.4, 6.6), (10.6, 8.0)]);
        }
    }
}

/// Botão quadrado só com ícone.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str, size: f32, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let bg = if resp.is_pointer_button_down_on() {
            v.widgets.active.weak_bg_fill
        } else if resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else if active {
            super::theme::ACCENT.gamma_multiply(0.18)
        } else {
            Color32::TRANSPARENT
        };
        let fg = if !ui.is_enabled() {
            super::theme::MUTED.gamma_multiply(0.5)
        } else if active {
            super::theme::ACCENT
        } else if resp.hovered() {
            Color32::WHITE
        } else {
            super::theme::TEXT
        };
        ui.painter().rect_filled(rect, 8.0, bg);
        paint(ui.painter(), rect.shrink(size * 0.24), icon, fg);
    }
    resp.on_hover_text(tooltip)
}
