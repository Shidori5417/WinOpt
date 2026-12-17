//! Window controls share the page header and its theme.
use super::{Palette, anim_factor, blend, rgb};
use eframe::egui::*;

const CELL: f32 = 38.;
const DIVIDER: f32 = 16.;
pub(super) const WIDTH: f32 = 3. * CELL + DIVIDER;

fn maximized(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

pub(super) fn drag_region(ui: &mut Ui) {
    // Register first so the actual navigation and caption buttons win hit testing.
    let mut rect = ui.available_rect_before_wrap();
    rect.min.y = ui.ctx().content_rect().top() + 5.;
    rect.max.y = ui.cursor().top() + 32.;
    let drag = ui.interact(rect, ui.id().with("window-drag"), Sense::click_and_drag());
    if drag.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized(ui.ctx())));
    } else if drag.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

pub(super) fn controls(ui: &mut Ui, p: Palette, duration: f32) {
    let (bounds, _) = ui.allocate_exact_size(vec2(WIDTH, 32.), Sense::hover());
    let mid = bounds.center().y;
    ui.painter().vline(
        bounds.left() + DIVIDER / 2.,
        mid - 9. ..=mid + 9.,
        Stroke::new(1.0_f32, p.border),
    );
    let restore = maximized(ui.ctx());
    for (index, (label, command)) in [
        ("Küçült", ViewportCommand::Minimized(true)),
        (
            if restore {
                "Önceki boyuta dön"
            } else {
                "Ekranı kapla"
            },
            ViewportCommand::Maximized(!restore),
        ),
        ("Kapat", ViewportCommand::Close),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::from_min_size(
            bounds.min + vec2(DIVIDER + index as f32 * CELL, 0.),
            vec2(CELL, 32.),
        );
        let id = ui.id().with(("window-button", index));
        let response = ui.interact(rect, id, Sense::click()).on_hover_text(label);
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
        let t = anim_factor(ui.ctx(), id.with("hover"), response.hovered(), duration);
        let close = index == 2;
        let hot = if close { rgb(0xc42b38) } else { p.sub };
        let fill = if response.is_pointer_button_down_on() {
            if close { rgb(0xa71929) } else { p.border }
        } else {
            blend(p.bg, hot, t)
        };
        let ink = if close && t > 0.48 {
            Color32::WHITE
        } else {
            p.fg
        };
        let painter = ui.painter();
        painter.rect_filled(rect.shrink2(vec2(1., 0.)), 6., fill);
        if response.has_focus() {
            painter.rect_stroke(rect, 6., Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
        }
        let c = rect.center();
        let stroke = Stroke::new(1.35_f32, ink);
        let square = Rect::from_center_size(c, Vec2::splat(11.));
        match index {
            0 => {
                painter.hline(square.x_range(), c.y, stroke);
            }
            1 if restore => {
                let back = Rect::from_min_size(square.min + vec2(2.5, 0.), Vec2::splat(8.5));
                painter.rect_stroke(back, 1.5, stroke, StrokeKind::Middle);
                painter.rect(
                    back.translate(vec2(-2.5, 2.5)),
                    1.5,
                    fill,
                    stroke,
                    StrokeKind::Middle,
                );
            }
            1 => {
                painter.rect_stroke(square, 2., stroke, StrokeKind::Middle);
            }
            _ => {
                painter.line_segment([square.left_top(), square.right_bottom()], stroke);
                painter.line_segment([square.left_bottom(), square.right_top()], stroke);
            }
        }
        if response.clicked() {
            // Follow the same close request path as Alt+F4, including write protection.
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

fn edge(rect: Rect, point: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    use ResizeDirection::*;
    if !rect.contains(point) {
        return None;
    }
    let x = (point.x - rect.left()).min(rect.right() - point.x);
    let y = (point.y - rect.top()).min(rect.bottom() - point.y);
    if x.min(y) > 5. {
        return None;
    }
    let west = point.x < rect.center().x;
    let north = point.y < rect.center().y;
    Some(if x.max(y) <= 12. {
        match (west, north) {
            (true, true) => (NorthWest, CursorIcon::ResizeNwSe),
            (false, false) => (SouthEast, CursorIcon::ResizeNwSe),
            (true, false) => (SouthWest, CursorIcon::ResizeNeSw),
            (false, true) => (NorthEast, CursorIcon::ResizeNeSw),
        }
    } else if x < y {
        (if west { West } else { East }, CursorIcon::ResizeHorizontal)
    } else {
        (
            if north { North } else { South },
            CursorIcon::ResizeVertical,
        )
    })
}

pub(super) fn resize_edges(ctx: &Context) {
    if maximized(ctx) || ctx.input(|i| i.viewport().fullscreen == Some(true)) {
        return;
    }
    let (pos, pressed) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
    if let Some((direction, cursor)) = pos.and_then(|p| edge(ctx.content_rect(), p)) {
        ctx.set_cursor_icon(cursor);
        if pressed {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buttons_send_the_requested_window_command_in_both_themes() {
        for light in [true, false] {
            for index in 0..3 {
                let ctx = Context::default();
                let mut origin = Pos2::ZERO;
                for frame in 0..3 {
                    let pos = origin + vec2(DIVIDER + (index as f32 + 0.5) * CELL, 16.);
                    let mut input = RawInput::default();
                    if frame > 0 {
                        input.events.push(Event::PointerMoved(pos));
                        input.events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: frame == 1,
                            modifiers: Modifiers::NONE,
                        });
                    }
                    let output = ctx.run(input, |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            origin = ui.cursor().min;
                            drag_region(ui);
                            controls(ui, Palette::get(light), 0.);
                        });
                    });
                    if frame == 2 {
                        let commands = &output.viewport_output[&ViewportId::ROOT].commands;
                        assert!(
                            matches!(
                                (index, commands.as_slice()),
                                (0, [ViewportCommand::Minimized(true)])
                                    | (1, [ViewportCommand::Maximized(true)])
                                    | (2, [ViewportCommand::Close])
                            ),
                            "{commands:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn edge_hit_testing_leaves_header_and_content_free() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(960., 610.));
        assert!(matches!(
            edge(r, pos2(3., 9.)),
            Some((ResizeDirection::NorthWest, _))
        ));
        assert!(matches!(
            edge(r, pos2(959., 300.)),
            Some((ResizeDirection::East, _))
        ));
        assert!(edge(r, pos2(920., 28.)).is_none());
        assert!(edge(r, r.center()).is_none());
    }
}
