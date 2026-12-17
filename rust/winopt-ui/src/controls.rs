//! Persistent controls. The caller owns focus order, state and frame time.
use crate::{
    Canvas, Color, Input, Rect,
    motion::{Tween, mix},
};

pub fn contains(point: Option<[f32; 2]>, [l, t, r, b]: Rect) -> bool {
    point.is_some_and(|[x, y]| (l..r).contains(&x) && (t..b).contains(&y))
}
#[derive(Default)]
pub struct Focus(Option<usize>);
impl Focus {
    pub fn navigate(&mut self, input: Input, order: &[usize]) {
        let index = order.iter().position(|id| Some(*id) == self.0);
        if index.is_none() || input.click.is_some() {
            self.0 = None;
        }
        if input.key == Some(9) && !order.is_empty() {
            let n = order.len();
            self.0 = Some(
                order[if input.shift {
                    (index.unwrap_or(0) + n - 1) % n
                } else {
                    index.map_or(0, |x| (x + 1) % n)
                }],
            );
        }
    }
    pub fn current(&self) -> Option<usize> {
        self.0
    }
}

pub struct Control {
    hover: Tween,
    press: Tween,
    selection: Tween,
}
impl Default for Control {
    fn default() -> Self {
        Self {
            hover: Tween::new(0.),
            press: Tween::new(0.),
            selection: Tween::new(0.),
        }
    }
}
#[derive(Clone, Copy)]
pub struct Style {
    pub surface: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub edge: Color,
}
pub struct Ui<'a> {
    pub canvas: &'a mut Canvas,
    pub input: Input,
    pub now: f64,
    pub focus: &'a mut Focus,
    pub style: Style,
}
impl Ui<'_> {
    pub fn menu_item(
        &mut self,
        state: &mut Control,
        id: usize,
        rect: Rect,
        text: &str,
        selected: bool,
    ) -> bool {
        let (clicked, hover, press) = self.interact(state, id, rect);
        let [l, t, r, b] = rect;
        let s = self.style;
        let active = self.animate(&mut state.selection, u8::from(selected) as f32, 0.12);
        self.canvas.rounded_rect(
            rect,
            9.,
            mix(
                s.surface,
                s.accent,
                active * 0.15 + hover * 0.09 + press * 0.05,
            ),
        );
        if selected {
            self.canvas
                .rounded_rect([l + 3., t + 10., l + 6., b - 10.], 1.5, s.accent);
        }
        self.canvas.label(
            [l + 16., t, r - 6., b],
            text,
            15.,
            selected,
            if selected { s.accent } else { s.text },
        );
        clicked
    }
    pub fn animate(&mut self, t: &mut Tween, target: f32, duration: f32) -> f32 {
        let v = t.update(target, self.now, duration, self.input.reduced_motion);
        if t.active() {
            self.canvas.request_animation_frame();
        }
        v
    }
    /// The down and up events must both belong to this target.
    fn interact(&mut self, state: &mut Control, id: usize, r: Rect) -> (bool, f32, f32) {
        let i = self.input;
        let hot = contains(i.pointer, r);
        let down = contains(i.press_origin, r);
        let clicked = down && contains(i.click, r);
        if clicked {
            self.focus.0 = Some(id);
        }
        let focused = self.focus.current() == Some(id);
        if focused {
            let [l, t, r, b] = r;
            self.canvas
                .rounded_rect([l - 3., t - 3., r + 3., b + 3.], 12., self.style.accent);
        }
        let hover = self.animate(&mut state.hover, u8::from(hot) as f32, 0.14);
        let press = self.animate(
            &mut state.press,
            u8::from(hot && down && i.click.is_none()) as f32,
            0.075,
        );
        (
            clicked || focused && matches!(i.key, Some(13 | 32)),
            hover,
            press,
        )
    }
    pub fn button(&mut self, state: &mut Control, id: usize, r: Rect, text: &str) -> bool {
        let (clicked, h, p) = self.interact(state, id, r);
        let [l, t, r, b] = r;
        let color = mix(
            [0.12, 0.34, 0.8, 1.],
            [0.055, 0.19, 0.55, 1.],
            h * 0.5 + p * 0.5,
        );
        self.canvas.rounded_rect([l, t + p, r, b], 9., color);
        self.canvas
            .label([l + 21., t + p, r - 6., b], text, 15., true, [1.; 4]);
        clicked
    }
    pub fn toggle(
        &mut self,
        state: &mut Control,
        id: usize,
        rect: Rect,
        text: &str,
        value: &mut bool,
    ) {
        let (clicked, h, p) = self.interact(state, id, rect);
        if clicked {
            *value = !*value;
        }
        let s = self.style;
        let x = self.animate(&mut state.selection, u8::from(*value) as f32, 0.17);
        let [l, t, r, b] = rect;
        let y = (t + b) * 0.5;
        self.canvas
            .rounded_rect(rect, 9., mix(s.surface, s.accent, h * 0.09));
        self.canvas
            .label([l + 16., t, r - 68., b], text, 15., true, s.text);
        self.canvas.rounded_rect(
            [r - 58., y - 12., r - 14., y + 12.],
            12.,
            mix(s.muted, s.accent, x),
        );
        self.canvas
            .circle([r - 46. + 20. * x, y], 9. - p, s.surface);
    }
    pub fn disclosure(
        &mut self,
        state: &mut Control,
        id: usize,
        rect: Rect,
        text: &str,
        open: &mut bool,
    ) {
        let (clicked, h, p) = self.interact(state, id, rect);
        if clicked {
            *open = !*open;
        }
        let [l, t, r, b] = rect;
        let s = self.style;
        self.canvas
            .rounded_rect(rect, 9., mix(s.surface, s.accent, h * 0.09 + p * 0.05));
        self.canvas
            .label([l + 16., t, r - 44., b], text, 15., true, s.text);
        self.canvas
            .chevron([r - 24., (t + b) * 0.5], 12., *open, s.accent);
    }
    pub fn progress(&mut self, state: &mut Tween, [l, t, r, b]: Rect, ratio: f32, color: Color) {
        let x = self.animate(
            state,
            if ratio.is_finite() {
                ratio.clamp(0., 1.)
            } else {
                0.
            },
            0.36,
        );
        self.canvas
            .rounded_rect([l, t, r, b], (b - t) / 2., self.style.edge);
        if x > 0. {
            self.canvas
                .rounded_rect([l, t, l + (r - l) * x, b], (b - t) / 2., color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_wraps_and_removed_focus_is_forgotten() {
        let mut f = Focus::default();
        let mut i = Input {
            key: Some(9),
            ..Default::default()
        };
        for id in [3, 5, 3] {
            f.navigate(i, &[3, 5]);
            assert_eq!(f.current(), Some(id));
        }
        i.shift = true;
        f.navigate(i, &[3, 5]);
        assert_eq!(f.current(), Some(5));
        f.navigate(Input::default(), &[3]);
        assert_eq!(f.current(), None);
    }
    #[test]
    fn drag_across_targets_does_not_click_and_keyboard_activates() {
        let mut c = Canvas::new(200., 80., false);
        let mut f = Focus::default();
        let mut state = Control::default();
        let rect = [0., 0., 120., 42.];
        let mut ui = Ui {
            canvas: &mut c,
            focus: &mut f,
            now: 1.,
            style: Style {
                surface: [0.; 4],
                muted: [0.; 4],
                accent: [1.; 4],
                text: [1.; 4],
                edge: [1.; 4],
            },
            input: Input {
                press_origin: Some([160., 2.]),
                click: Some([40., 2.]),
                reduced_motion: true,
                ..Default::default()
            },
        };
        assert!(!ui.button(&mut state, 1, rect, "Test"));
        ui.input.press_origin = ui.input.click;
        assert!(ui.button(&mut state, 1, rect, "Test"));
        ui.input = Input {
            key: Some(32),
            reduced_motion: true,
            ..Default::default()
        };
        let mut value = false;
        ui.toggle(&mut state, 1, rect, "Test", &mut value);
        assert!(value);
        assert!(!ui.canvas.animation_requested());
    }
}
