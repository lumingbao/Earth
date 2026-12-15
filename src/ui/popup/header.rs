use super::*;

pub(super) fn render_header(
    ui: &mut Ui,
    settings: &mut AppSettings,
    state: &mut PopupState,
    palette: &EarthPalette,
    actions: &mut Vec<PopupAction>,
) {
    ui.horizontal(|ui| {
        let show_search = settings.search_box_visibility == SearchBoxVisibility::Always
            || !state.search_query.is_empty()
            || state.ime_composing;

        let right_controls_width = 166.0;
        let search_outer_w = (ui.available_width() - right_controls_width).max(90.0);

        let frame_fill = if show_search {
            palette.card_bg
        } else {
            Color32::TRANSPARENT
        };
        let hint = if show_search {
            t("header.search_hint")
        } else {
            t("header.search_hint_typing")
        };

        let search_row_h = 22.0;
        let search_margin = egui::Margin {
            left: 10,
            right: 4,
            top: 4,
            bottom: 4,
        };
        let search_inner_w = (search_outer_w - search_margin.sum().x).max(74.0);

        let mut search_focused = false;
        let mut search_hovered = false;
        let search_frame = egui::Frame::NONE
            .fill(frame_fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(255))
            .inner_margin(search_margin)
            .show(ui, |ui| {
                ui.set_min_size(vec2(search_inner_w, search_row_h));
                ui.set_max_size(vec2(search_inner_w, search_row_h));
                ui.spacing_mut().interact_size.y = search_row_h;
                ui.horizontal_centered(|ui| {
                    if show_search {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        paint_svg_icon(ui, icon_rect, SvgIcon::Search, palette.text_secondary);
                    }

                    let reserve_right = if !show_search {
                        4.0
                    } else if state.search_query.is_empty() {
                        46.0
                    } else {
                        74.0
                    };
                    let edit_w = (ui.available_width() - reserve_right).max(40.0);
                    let mut output = egui::TextEdit::singleline(&mut state.search_query)
                        .id_salt("earth_search_input")
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::symmetric(2, 0))
                        .align(egui::Align2::LEFT_CENTER)
                        .min_size(vec2(edit_w, search_row_h))
                        .desired_width(edit_w)
                        .show(ui);
                    search_focused = output.response.has_focus();
                    search_hovered = output.response.hovered();
                    if state.request_search_focus {
                        output.response.request_focus();
                        let end = egui::text::CCursor::new(state.search_query.chars().count());
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(end)));
                        output.state.store(ui.ctx(), output.response.id);
                        state.request_search_focus = false;
                        search_focused = true;
                    }

                    if show_search {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // GOSTOCK pill badge for search mode indicator (right-aligned)
                            let mode_btn = egui::Button::new(
                                RichText::new(settings.search_mode.label())
                                    .size(10.5)
                                    .color(palette.accent_text),
                            )
                            .fill(palette.surface_bg)
                            .stroke(Stroke::new(1.0, palette.border_strong))
                            .corner_radius(CornerRadius::same(255));
                            if padded_button(ui, mode_btn, vec2(8.0, 2.0))
                                .on_hover_text(t("header.search_mode_tip"))
                                .clicked()
                            {
                                settings.search_mode = match settings.search_mode {
                                    SearchMode::Exact => SearchMode::Fuzzy,
                                    SearchMode::Fuzzy => SearchMode::Regex,
                                    SearchMode::Regex => SearchMode::Exact,
                                };
                                actions.push(PopupAction::SettingsChanged);
                            }

                            if !state.search_query.is_empty() && dismiss_button(ui).clicked() {
                                state.search_query.clear();
                                state.request_search_focus = true;
                            }
                        });
                    }
                });
            });

        state.search_focused = search_focused;

        if show_search {
            let sr = search_frame.response.rect;
            let border_color = if search_focused {
                palette.accent
            } else if search_hovered || search_frame.response.hovered() {
                palette.border_strong
            } else {
                palette.border_subtle
            };
            if search_focused {
                ui.painter().rect_stroke(
                    sr.expand(1.5),
                    CornerRadius::same(255),
                    Stroke::new(2.0, tint(palette.accent, 34)),
                    egui::StrokeKind::Inside,
                );
            }
            ui.painter().rect_stroke(
                sr,
                CornerRadius::same(255),
                Stroke::new(1.0, border_color),
                egui::StrokeKind::Inside,
            );
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            #[cfg(target_os = "macos")]
            let prefs_shortcut = "⌘,";
            #[cfg(not(target_os = "macos"))]
            let prefs_shortcut = "Ctrl+,";
            let settings_tip = tf("header.settings_tip", &[("shortcut", prefs_shortcut)]);
            if icon_button(ui, 28.0, false, &settings_tip, palette, SvgIcon::Settings).clicked() {
                actions.push(PopupAction::OpenSettings);
            }

            let preview_shortcut = format_shortcut_display(&settings.hotkey_preview);
            let preview_tip = tf("header.workbench_tip", &[("shortcut", &preview_shortcut)]);
            if icon_button(
                ui,
                28.0,
                state.preview_open,
                &preview_tip,
                palette,
                SvgIcon::PanelRight,
            )
            .clicked()
            {
                state.toggle_preview();
            }

            if icon_button(
                ui,
                28.0,
                settings.enable_privacy_masking,
                t("header.privacy_tip"),
                palette,
                if settings.enable_privacy_masking {
                    SvgIcon::ShieldCheck
                } else {
                    SvgIcon::Shield
                },
            )
            .clicked()
            {
                settings.enable_privacy_masking = !settings.enable_privacy_masking;
                state.clear_sensitive_context();
                actions.push(PopupAction::SettingsChanged);
            }

            let pause_tip = if settings.paused {
                t("header.pause_resume_tip")
            } else {
                t("header.pause_active_tip")
            };
            if icon_button(
                ui,
                28.0,
                settings.paused,
                pause_tip,
                palette,
                if settings.paused {
                    SvgIcon::Play
                } else {
                    SvgIcon::Pause
                },
            )
            .clicked()
            {
                actions.push(PopupAction::TogglePause);
            }

            let pin_tip = if state.window_pinned {
                t("header.window_pinned_tip")
            } else {
                t("header.window_unpinned_tip")
            };
            let pinned_now = state.window_pinned;
            if icon_button(
                ui,
                28.0,
                pinned_now,
                pin_tip,
                palette,
                if pinned_now {
                    SvgIcon::PinFilled
                } else {
                    SvgIcon::Pin
                },
            )
            .clicked()
            {
                state.window_pinned = !state.window_pinned;
                actions.push(PopupAction::ToggleWindowPin);
            }
        });
    });
}

pub(super) fn render_filter_strip(
    ui: &mut Ui,
    collections: &[Collection],
    state: &mut PopupState,
    palette: &EarthPalette,
    actions: &mut Vec<PopupAction>,
) {
    let (pointer_pos, pointer_released, scroll_delta, dt) = ui.ctx().input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.any_released(),
            i.smooth_scroll_delta,
            i.stable_dt.clamp(0.008, 0.1),
        )
    });
    let dragging = state.active_item_drag.is_some();

    let strip_w = ui.available_width();
    let strip_top = ui.cursor().min;
    let approx_strip_rect = egui::Rect::from_min_size(strip_top, vec2(strip_w, 24.0));
    let prev_max_scroll = (state.filter_content_w - strip_w).max(0.0);
    let prev_can_left = state.filter_scroll_x > 2.0;
    let prev_can_right = prev_max_scroll > 2.0 && state.filter_scroll_x < prev_max_scroll - 2.0;

    // Predict edge scroll-arrow hitboxes so clicking an overlay arrow never clicks a capsule beneath it.
    let arrow_size = 20.0f32;
    let arrow_pad = 1.0f32;
    let make_left_btn_rect = |r: egui::Rect| {
        egui::Rect::from_center_size(
            pos2(r.left() + arrow_size * 0.5 + arrow_pad, r.center().y),
            vec2(arrow_size, arrow_size),
        )
    };
    let make_right_btn_rect = |r: egui::Rect| {
        egui::Rect::from_center_size(
            pos2(r.right() - arrow_size * 0.5 - arrow_pad, r.center().y),
            vec2(arrow_size, arrow_size),
        )
    };
    let pointer_on_overlay_arrow = !dragging
        && pointer_pos.is_some_and(|p| {
            (prev_can_left && make_left_btn_rect(approx_strip_rect).contains(p))
                || (prev_can_right && make_right_btn_rect(approx_strip_rect).contains(p))
        });

    // Convert vertical mouse wheel scrolling while hovering the strip into horizontal scroll.
    let pointer_in_strip =
        pointer_pos.is_some_and(|p| approx_strip_rect.expand2(vec2(0.0, 2.0)).contains(p));
    if pointer_in_strip && prev_max_scroll > 2.0 {
        if scroll_delta.x.abs() > 0.5 {
            // Native horizontal trackpad scroll takes priority over button animation.
            state.filter_scroll_target_x = None;
        } else if scroll_delta.y.abs() > 0.1 {
            let base = state
                .filter_scroll_target_x
                .unwrap_or(state.filter_scroll_x);
            let next = (base - scroll_delta.y * 1.35).clamp(0.0, prev_max_scroll);
            state.filter_scroll_target_x = Some(next);
        }
    }

    // Auto-scroll strip when dragging an item near its left/right edges so offscreen collections are reachable.
    let mut drag_edge_scrolling = false;
    if dragging
        && prev_max_scroll > 2.0
        && let Some(pos) = pointer_pos
        && pos.y >= approx_strip_rect.top() - 8.0
        && pos.y <= approx_strip_rect.bottom() + 8.0
    {
        let edge_zone = 36.0;
        let speed = 260.0;
        if prev_can_right
            && pos.x >= approx_strip_rect.right() - edge_zone
            && pos.x <= approx_strip_rect.right() + 10.0
        {
            state.filter_scroll_target_x = None;
            state.filter_scroll_x = (state.filter_scroll_x + speed * dt).min(prev_max_scroll);
            drag_edge_scrolling = true;
            ui.ctx().request_repaint();
        } else if prev_can_left
            && pos.x >= approx_strip_rect.left() - 10.0
            && pos.x <= approx_strip_rect.left() + edge_zone
        {
            state.filter_scroll_target_x = None;
            state.filter_scroll_x = (state.filter_scroll_x - speed * dt).max(0.0);
            drag_edge_scrolling = true;
            ui.ctx().request_repaint();
        }
    }

    // Advance smooth horizontal scroll animation when triggered by arrow click, wheel, or keyboard tab.
    let mut drive_scroll_offset = drag_edge_scrolling;
    if let Some(target) = state.filter_scroll_target_x {
        let clamped_target = target.clamp(0.0, prev_max_scroll.max(target));
        let diff = clamped_target - state.filter_scroll_x;
        if diff.abs() < 0.75 {
            state.filter_scroll_x = clamped_target;
            state.filter_scroll_target_x = None;
        } else {
            let blend = (1.0 - (-18.0 * dt).exp()).clamp(0.18, 1.0);
            state.filter_scroll_x += diff * blend;
            ui.ctx().request_repaint();
        }
        drive_scroll_offset = true;
    }

    let mut scroll_area = ScrollArea::horizontal()
        .id_salt("earth_filter_capsules")
        .max_width(strip_w)
        .max_height(32.0)
        .auto_shrink([false, true])
        .scroll_source(desktop_scroll_source())
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if drive_scroll_offset {
        scroll_area = scroll_area.horizontal_scroll_offset(state.filter_scroll_x);
    }

    let mut active_capsule_rect: Option<egui::Rect> = None;
    let mut clicked_capsule_rect: Option<egui::Rect> = None;
    let scroll_output = scroll_area.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.5;
            let pills = [
                (CategoryFilter::All, t("filter.all")),
                (CategoryFilter::Text, t("filter.text")),
                (CategoryFilter::Image, t("filter.image")),
                (CategoryFilter::Files, t("filter.files")),
                (CategoryFilter::Pinned, t("filter.pinned")),
            ];

            for (filter, label) in pills {
                let active = state.filter == filter;
                let resp = capsule_button(
                    ui,
                    active,
                    label,
                    None,
                    !pointer_on_overlay_arrow,
                    palette,
                    || {
                        if state.filter != filter {
                            state.filter = filter;
                            state.reset_list_navigation();
                        }
                    },
                );
                if dragging
                    && filter == CategoryFilter::Pinned
                    && let Some(pos) = pointer_pos
                    && ui.clip_rect().contains(pos)
                    && resp.rect.contains(pos)
                {
                    ui.painter().rect_stroke(
                        resp.rect.expand(1.0),
                        CornerRadius::same(255),
                        Stroke::new(2.0, palette.accent),
                        egui::StrokeKind::Inside,
                    );
                    if pointer_released && let Some(drag) = state.active_item_drag.take() {
                        actions.push(PopupAction::BatchSetPinned {
                            ids: drag.ids,
                            pinned: true,
                        });
                    }
                }
                if !pointer_on_overlay_arrow && resp.clicked() {
                    clicked_capsule_rect = Some(resp.rect);
                }
                if active {
                    active_capsule_rect = Some(resp.rect);
                }
            }

            for col in collections {
                let dot = parse_hex_color32(&col.color_hex);
                let f = CategoryFilter::Collection(col.id);
                let active = state.filter == f;
                let resp = capsule_button(
                    ui,
                    active,
                    &col.name,
                    dot,
                    !pointer_on_overlay_arrow,
                    palette,
                    || {
                        if state.filter != f {
                            state.filter = f;
                            state.reset_list_navigation();
                        }
                    },
                );
                if dragging
                    && let Some(pos) = pointer_pos
                    && ui.clip_rect().contains(pos)
                    && resp.rect.contains(pos)
                {
                    ui.painter().rect_stroke(
                        resp.rect.expand(1.0),
                        CornerRadius::same(255),
                        Stroke::new(2.0, palette.accent),
                        egui::StrokeKind::Inside,
                    );
                    if pointer_released && let Some(drag) = state.active_item_drag.take() {
                        actions.push(PopupAction::BatchSetCollection {
                            ids: drag.ids,
                            collection_id: Some(col.id),
                        });
                    }
                }
                if !pointer_on_overlay_arrow && resp.clicked() {
                    clicked_capsule_rect = Some(resp.rect);
                }
                if active {
                    active_capsule_rect = Some(resp.rect);
                }
            }
        });
    });

    let strip_h = scroll_output.content_size.y.clamp(22.0, 32.0);
    let inner_rect = egui::Rect::from_min_size(
        scroll_output.inner_rect.min,
        vec2(scroll_output.inner_rect.width(), strip_h),
    );
    let content_w = scroll_output.content_size.x;
    let max_scroll = (content_w - inner_rect.width()).max(0.0);
    state.filter_content_w = content_w;
    state.filter_scroll_x = scroll_output
        .state
        .clamped_offset()
        .x
        .clamp(0.0, max_scroll);
    if let Some(target) = state.filter_scroll_target_x {
        state.filter_scroll_target_x = Some(target.clamp(0.0, max_scroll));
    }

    // Auto-center clicked capsule when it sits past the center dead-zone toward an overflowing side,
    // so clicking tabs along the right half naturally reveals hidden tabs ahead and clicking along
    // the left half glides back toward earlier tabs.
    if let Some(cap_rect) = clicked_capsule_rect
        && max_scroll > 2.0
    {
        let dead_zone = 20.0;
        let offset_from_center = cap_rect.center().x - inner_rect.center().x;
        let should_advance_right =
            offset_from_center > dead_zone && state.filter_scroll_x < max_scroll - 2.0;
        let should_retreat_left = offset_from_center < -dead_zone && state.filter_scroll_x > 2.0;
        if should_advance_right || should_retreat_left {
            let target = (state.filter_scroll_x + offset_from_center).clamp(0.0, max_scroll);
            state.filter_scroll_target_x = Some(target);
            ui.ctx().request_repaint();
        }
    }

    // Keep keyboard-selected active filter cleanly inside the unobscured center region.
    if state.scroll_to_filter {
        state.scroll_to_filter = false;
        if let Some(cap_rect) = active_capsule_rect
            && max_scroll > 2.0
        {
            let cap_left = cap_rect.left() - inner_rect.left() + state.filter_scroll_x;
            let cap_right = cap_rect.right() - inner_rect.left() + state.filter_scroll_x;
            let safe_pad = 30.0;
            if cap_left < state.filter_scroll_x + safe_pad {
                state.filter_scroll_target_x = Some((cap_left - safe_pad).max(0.0));
                ui.ctx().request_repaint();
            } else if cap_right > state.filter_scroll_x + inner_rect.width() - safe_pad {
                state.filter_scroll_target_x =
                    Some((cap_right + safe_pad - inner_rect.width()).clamp(0.0, max_scroll));
                ui.ctx().request_repaint();
            }
        }
    }

    let can_scroll_left = state.filter_scroll_x > 2.0;
    let can_scroll_right = max_scroll > 2.0 && state.filter_scroll_x < max_scroll - 2.0;
    let page_step = (inner_rect.width() * 0.62).max(110.0);
    let solid_edge_w = 20.0f32;
    let fade_grad_w = 22.0f32;

    if can_scroll_left {
        let solid_rect = egui::Rect::from_min_max(
            inner_rect.left_top(),
            pos2(inner_rect.left() + solid_edge_w, inner_rect.bottom()),
        );
        let grad_rect = egui::Rect::from_min_max(
            pos2(solid_rect.right(), inner_rect.top()),
            pos2(
                (solid_rect.right() + fade_grad_w).min(inner_rect.right()),
                inner_rect.bottom(),
            ),
        );
        ui.painter()
            .rect_filled(solid_rect, CornerRadius::ZERO, palette.window_bg);
        paint_horizontal_fade(ui.painter(), grad_rect, palette.window_bg, true);

        let btn_rect = make_left_btn_rect(inner_rect);
        let resp = filter_scroll_arrow_button(
            ui,
            btn_rect,
            "earth_filter_scroll_left",
            true,
            t("filter.scroll_left_tip"),
            palette,
        );
        if resp.clicked() {
            let base = state
                .filter_scroll_target_x
                .unwrap_or(state.filter_scroll_x);
            state.filter_scroll_target_x = Some((base - page_step).max(0.0));
            ui.ctx().request_repaint();
        }
    }

    if can_scroll_right {
        let solid_rect = egui::Rect::from_min_max(
            pos2(inner_rect.right() - solid_edge_w, inner_rect.top()),
            inner_rect.right_bottom(),
        );
        let grad_rect = egui::Rect::from_min_max(
            pos2(
                (solid_rect.left() - fade_grad_w).max(inner_rect.left()),
                inner_rect.top(),
            ),
            pos2(solid_rect.left(), inner_rect.bottom()),
        );
        ui.painter()
            .rect_filled(solid_rect, CornerRadius::ZERO, palette.window_bg);
        paint_horizontal_fade(ui.painter(), grad_rect, palette.window_bg, false);

        let btn_rect = make_right_btn_rect(inner_rect);
        let resp = filter_scroll_arrow_button(
            ui,
            btn_rect,
            "earth_filter_scroll_right",
            false,
            t("filter.scroll_right_tip"),
            palette,
        );
        if resp.clicked() {
            let base = state
                .filter_scroll_target_x
                .unwrap_or(state.filter_scroll_x);
            state.filter_scroll_target_x = Some((base + page_step).min(max_scroll));
            ui.ctx().request_repaint();
        }
    }
}

fn paint_horizontal_fade(
    painter: &egui::Painter,
    rect: egui::Rect,
    bg: Color32,
    solid_on_left: bool,
) {
    if rect.width() <= 0.5 || rect.height() <= 0.5 {
        return;
    }
    let clear = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 0);
    let (left_c, right_c) = if solid_on_left {
        (bg, clear)
    } else {
        (clear, bg)
    };
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left_c);
    mesh.colored_vertex(rect.right_top(), right_c);
    mesh.colored_vertex(rect.left_bottom(), left_c);
    mesh.colored_vertex(rect.right_bottom(), right_c);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn filter_scroll_arrow_button(
    ui: &mut Ui,
    rect: egui::Rect,
    id_salt: &str,
    point_left: bool,
    tooltip: &str,
    palette: &EarthPalette,
) -> egui::Response {
    let resp = ui
        .interact(rect, ui.scope_id().with(id_salt), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let hovered = resp.hovered();
    let fill = if hovered {
        palette.row_hover_bg
    } else {
        palette.card_bg
    };
    let stroke_color = if hovered {
        palette.border_strong
    } else {
        palette.border
    };
    let chevron_color = if hovered {
        palette.accent
    } else {
        palette.text_secondary
    };
    let p = ui.painter();
    let radius = rect.width().min(rect.height()) * 0.5;
    p.circle_filled(rect.center(), radius, fill);
    p.circle_stroke(rect.center(), radius, Stroke::new(1.0, stroke_color));

    let c = rect.center();
    let dx = 2.4f32;
    let dy = 3.8f32;
    let pts = if point_left {
        vec![
            pos2(c.x + dx * 0.6, c.y - dy),
            pos2(c.x - dx * 0.8, c.y),
            pos2(c.x + dx * 0.6, c.y + dy),
        ]
    } else {
        vec![
            pos2(c.x - dx * 0.6, c.y - dy),
            pos2(c.x + dx * 0.8, c.y),
            pos2(c.x - dx * 0.6, c.y + dy),
        ]
    };
    p.add(egui::Shape::line(pts, Stroke::new(1.5, chevron_color)));
    resp
}

pub(super) fn capsule_button(
    ui: &mut Ui,
    active: bool,
    label: &str,
    dot_color: Option<Color32>,
    allow_click: bool,
    palette: &EarthPalette,
    on_click: impl FnOnce(),
) -> egui::Response {
    let fill = if active {
        palette.accent
    } else {
        palette.card_bg
    };
    let stroke = Stroke::NONE;
    let text_color = if active {
        palette.on_accent
    } else {
        palette.text_secondary
    };

    let font = FontId::proportional(11.5);
    let mut job = egui::text::LayoutJob::default();
    if let Some(dot) = dot_color {
        job.append(
            "● ",
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color: if active { palette.on_accent } else { dot },
                ..Default::default()
            },
        );
    }
    job.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: font,
            color: text_color,
            ..Default::default()
        },
    );

    let btn = egui::Button::new(job)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(255))
        .min_size(vec2(0.0, 23.0))
        .sense(if allow_click {
            Sense::click()
        } else {
            Sense::hover()
        });
    let resp = padded_button(ui, btn, vec2(9.0, 4.5));
    if allow_click && resp.clicked() {
        on_click();
    }
    resp
}
