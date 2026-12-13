//! Widget element model: colors, rectangles, and the per-frame element list.

use std::ffi::{c_char, CString};

use egui::Color32;

/// sRGB channels are 0..255; alpha is linear and in 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Result<Self, String> {
        let channels = [r, g, b, a];
        if channels.iter().any(|v| !v.is_finite()) {
            return Err("RGBA channels must be finite numbers".to_string());
        }
        if [r, g, b].iter().any(|v| !(0.0..=255.0).contains(v)) {
            return Err("RGB channels must be in 0..255".to_string());
        }
        if !(0.0..=1.0).contains(&a) {
            return Err("alpha must be in 0..1 (0 is transparent, 1 is opaque)".to_string());
        }
        Ok(Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32,
        })
    }

    pub(crate) fn color32(self) -> Color32 {
        Color32::from_rgba_unmultiplied(
            (self.r * 255.0).round() as u8,
            (self.g * 255.0).round() as u8,
            (self.b * 255.0).round() as u8,
            (self.a * 255.0).round() as u8,
        )
    }

    /// Convert sRGB to linear RGB for shader-light calculations.
    pub(crate) fn srgba(self) -> [f32; 4] {
        fn linear(v: f32) -> f32 {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        [linear(self.r), linear(self.g), linear(self.b), self.a]
    }

    pub(crate) fn text_color(self) -> Color32 {
        let linear = self.srgba();
        let luminance = linear[0] * 0.2126 + linear[1] * 0.7152 + linear[2] * 0.0722;
        if self.a > 0.65 && luminance > 0.38 {
            Color32::from_rgb(8, 12, 20)
        } else {
            Color32::from_rgb(240, 245, 255)
        }
    }

    /// A slightly brighter interaction color, preserving the caller's alpha.
    pub(crate) fn energized(self) -> Self {
        Self {
            r: (self.r * 1.12 + 0.04).min(1.0),
            g: (self.g * 1.12 + 0.04).min(1.0),
            b: (self.b * 1.12 + 0.04).min(1.0),
            a: self.a,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Element {
    Panel {
        id: String,
        rect: Rect,
        color: Rgba,
    },
    Label {
        text: String,
        rect: Rect,
        color: Rgba,
        numeric: bool,
    },
    Heading {
        text: String,
        rect: Rect,
        color: Rgba,
    },
    Button {
        id: String,
        text: String,
        rect: Rect,
        color: Rgba,
    },
    TextInput {
        id: String,
        text: String,
        rect: Rect,
        color: Rgba,
    },
    Slider {
        id: String,
        value: f64,
        min: f64,
        max: f64,
        rect: Rect,
        color: Rgba,
    },
    Checkbox {
        id: String,
        text: String,
        checked: bool,
        rect: Rect,
        color: Rgba,
    },
    Progress {
        value: f64,
        rect: Rect,
        color: Rgba,
    },
    Separator {
        rect: Rect,
        color: Rgba,
    },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub(crate) fn new(x: f64, y: f64, w: f64, h: f64) -> Result<Self, String> {
        if [x, y, w, h].iter().any(|v| !v.is_finite()) || w <= 0.0 || h <= 0.0 {
            return Err("widget rectangle needs finite x/y and positive width/height".to_string());
        }
        Ok(Self {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        })
    }

    pub(crate) fn egui(self) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(self.x, self.y), egui::vec2(self.w, self.h))
    }
}

/// Editable text is owned by the runtime. Old allocations are retained because
/// a press value may still refer to the string returned during the prior frame.
#[derive(Debug)]
pub(crate) struct TextState {
    pub value: String,
    history: Vec<CString>,
}

impl TextState {
    pub(crate) fn new(value: String) -> Self {
        let mut history = Vec::new();
        history.push(text_cstring(&value));
        Self { value, history }
    }

    pub(crate) fn update(&mut self, value: String) {
        if value != self.value {
            self.value = value.clone();
            self.history.push(text_cstring(&value));
        }
    }

    pub(crate) fn pointer(&self) -> *const c_char {
        self.history
            .last()
            .map(|value| value.as_ptr())
            .unwrap_or(std::ptr::null())
    }
}

pub(crate) fn text_cstring(value: &str) -> CString {
    CString::new(value.replace('\0', " ")).expect("NULs were replaced")
}

pub(crate) fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.3}")
    }
}
