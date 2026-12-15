use crate::ui::theme::EarthPalette;
use egui::{Color32, CornerRadius, Rect, Sense, Stroke, Ui, pos2, vec2};

pub fn draw_earth_emblem(
    ui: &mut Ui,
    size: f32,
    palette: &EarthPalette,
    paused: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::drag());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let center = rect.center();
        let r = size * 0.36;

        // Ant Design Daybreak Blue -> Cyan radial globe
        let (c_outer, c_inner) = if paused {
            (palette.text_muted, palette.text_secondary)
        } else {
            (palette.accent, palette.accent_secondary)
        };
        let steps = 10;
        let highlight = pos2(center.x - r * 0.28, center.y - r * 0.28);
        for i in 0..steps {
            let t = i as f32 / (steps - 1) as f32;
            let rr = r * (1.0 - t * 0.78);
            let c = lerp_color(c_outer, c_inner, t);
            let cc = pos2(
                center.x + (highlight.x - center.x) * t,
                center.y + (highlight.y - center.y) * t,
            );
            p.circle_filled(cc, rr, c);
        }

        // Meridian arc inside globe
        p.line_segment(
            [
                pos2(center.x, center.y - r * 0.85),
                pos2(center.x, center.y + r * 0.85),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 175)),
        );
        p.line_segment(
            [
                pos2(center.x - r * 0.85, center.y),
                pos2(center.x + r * 0.85, center.y),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 155)),
        );

        // Tilted orbital ring
        let ring_color = if paused {
            palette.text_secondary
        } else if palette.is_dark {
            palette.accent_hover
        } else {
            palette.accent_active
        };
        let pts: Vec<egui::Pos2> = (0..=20)
            .map(|i| {
                let t = -0.2 + (i as f32 / 20.0) * std::f32::consts::PI * 1.4;
                let rx = t.cos() * size * 0.48;
                let ry = t.sin() * size * 0.17;
                let angle = -0.38f32;
                let x = center.x + rx * angle.cos() - ry * angle.sin();
                let y = center.y + rx * angle.sin() + ry * angle.cos();
                pos2(x, y)
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(1.6, ring_color)));
    }
    response
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvgIcon {
    Pin,
    PinFilled,
    Pause,
    Play,
    Shield,
    ShieldCheck,
    PanelRight,
    Settings,
    Search,
    Link,
    File,
    PinBadge,
}

impl SvgIcon {
    pub fn source(self) -> egui::ImageSource<'static> {
        match self {
            Self::Pin => egui::include_image!("../../assets/icons/pin.svg"),
            Self::PinFilled => egui::include_image!("../../assets/icons/pin-filled.svg"),
            Self::Pause => egui::include_image!("../../assets/icons/pause.svg"),
            Self::Play => egui::include_image!("../../assets/icons/play.svg"),
            Self::Shield => egui::include_image!("../../assets/icons/shield.svg"),
            Self::ShieldCheck => egui::include_image!("../../assets/icons/shield-check.svg"),
            Self::PanelRight => egui::include_image!("../../assets/icons/panel-right.svg"),
            Self::Settings => egui::include_image!("../../assets/icons/settings.svg"),
            Self::Search => egui::include_image!("../../assets/icons/search.svg"),
            Self::Link => egui::include_image!("../../assets/icons/link.svg"),
            Self::File => egui::include_image!("../../assets/icons/file.svg"),
            Self::PinBadge => egui::include_image!("../../assets/icons/pin-badge.svg"),
        }
    }
}

pub fn paint_svg_icon(ui: &Ui, rect: Rect, icon: SvgIcon, color: Color32) {
    egui::Image::new(icon.source())
        .fit_to_exact_size(rect.size())
        .tint(color)
        .paint_at(ui, rect);
}

pub fn icon_button(
    ui: &mut Ui,
    size: f32,
    active: bool,
    tooltip: &str,
    palette: &EarthPalette,
    icon: SvgIcon,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        // Behance GOSTOCK squircle icon container (#F1F4F9 default, #EFF4FF active)
        if active {
            p.rect_filled(rect, CornerRadius::same(10), palette.accent_soft);
            p.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, palette.border_strong),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            p.rect_filled(rect, CornerRadius::same(10), palette.row_hover_bg);
            p.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, palette.border),
                egui::StrokeKind::Inside,
            );
        } else {
            p.rect_filled(rect, CornerRadius::same(10), palette.card_bg);
        }
        let color = if active {
            palette.accent
        } else if response.hovered() {
            palette.accent_hover
        } else {
            palette.text_primary
        };
        let icon_side = (size * 0.57).round().max(12.0);
        let icon_rect = Rect::from_center_size(rect.center(), vec2(icon_side, icon_side));
        paint_svg_icon(ui, icon_rect, icon, color);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_svg_icons_parse_and_rasterize_cleanly() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let all = [
            SvgIcon::Pin,
            SvgIcon::PinFilled,
            SvgIcon::Pause,
            SvgIcon::Play,
            SvgIcon::Shield,
            SvgIcon::ShieldCheck,
            SvgIcon::PanelRight,
            SvgIcon::Settings,
            SvgIcon::Search,
            SvgIcon::Link,
            SvgIcon::File,
            SvgIcon::PinBadge,
        ];
        let mut ready_count = 0usize;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(256.0, 64.0))),
                ..Default::default()
            },
            |ui| {
                for (idx, icon) in all.iter().enumerate() {
                    let rect = Rect::from_min_size(pos2(idx as f32 * 20.0, 8.0), vec2(16.0, 16.0));
                    let load = egui::Image::new(icon.source())
                        .fit_to_exact_size(rect.size())
                        .load_for_size(ui.ctx(), rect.size());
                    match load {
                        Ok(egui::load::TexturePoll::Ready { texture }) => {
                            assert!(
                                texture.size.x >= 16.0 && texture.size.y >= 16.0,
                                "unexpected texture size for {icon:?}: {:?}",
                                texture.size
                            );
                            ready_count += 1;
                        }
                        Ok(egui::load::TexturePoll::Pending { .. }) => {
                            panic!("embedded SVG {icon:?} should load synchronously");
                        }
                        Err(err) => {
                            panic!("embedded SVG {icon:?} failed to parse/rasterize: {err}");
                        }
                    }
                    paint_svg_icon(ui, rect, *icon, Color32::WHITE);
                }
            },
        );
        out.textures_delta.clear();
        assert_eq!(ready_count, all.len());
    }
}
