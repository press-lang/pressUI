//! eframe/wgpu application: drives the declarative view callback each frame
//! and draws the recorded elements.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, Id, RichText};

use press_plugin::{callback, global_context, Call, Context, Error, PressResult, Value};

use crate::glass;
use crate::model::Element;
use crate::state::state;

/// The view callback is invoked by the event loop on each frame.
/// It calls back into the host to run the user's view function.
fn view_callback(_ctx: Arc<Context>, name: &str) -> PressResult {
    callback(name)
}

pub(crate) struct PressUiApp {
    ctx: Arc<Context>,
    view_name: String,
}

impl PressUiApp {
    fn new(cc: &eframe::CreationContext<'_>, ctx: Arc<Context>, view_name: String) -> Self {
        if let Some(render_state) = cc.wgpu_render_state.as_ref() {
            glass::Resources::install(render_state);
        }
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals.dark_mode = true;
        style.visuals.window_fill = Color32::TRANSPARENT;
        style.visuals.panel_fill = Color32::TRANSPARENT;
        style.visuals.extreme_bg_color = Color32::TRANSPARENT;
        style.visuals.hyperlink_color = Color32::from_rgb(130, 205, 255);
        style.visuals.widgets.noninteractive.bg_fill = Color32::from_black_alpha(18);
        style.visuals.widgets.noninteractive.weak_bg_fill = Color32::from_black_alpha(12);
        style.visuals.widgets.noninteractive.bg_stroke =
            egui::Stroke::new(1.0_f32, Color32::from_white_alpha(32));
        style.visuals.widgets.inactive.bg_fill = Color32::from_white_alpha(10);
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_white_alpha(7);
        style.visuals.widgets.hovered.bg_fill = Color32::from_white_alpha(24);
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(16);
        style.visuals.widgets.active.bg_fill = Color32::from_white_alpha(34);
        style.visuals.widgets.active.weak_bg_fill = Color32::from_white_alpha(22);
        style.visuals.selection.bg_fill = Color32::from_rgb(70, 150, 220).gamma_multiply(0.55);
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        cc.egui_ctx.set_style(style);
        Self { ctx, view_name }
    }
}

impl eframe::App for PressUiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        state().expect("pressUI state").elements.clear();

        // Call the host's view function
        let result = view_callback(self.ctx.clone(), &self.view_name);
        match result {
            Ok(Value::String(s)) if s == "quit" => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            Ok(Value::Error(message)) => {
                eprintln!("pressUI view error: {}", message);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            Err(e) => {
                eprintln!("pressUI view error: {}", e);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            _ => {}
        }

        let (background, elements, close_requested) = {
            let state = state().expect("pressUI state");
            (
                state.background,
                state.elements.clone(),
                state.close_requested,
            )
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(background.color32()))
            .show(ctx, |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect(), 0.0, background.color32());
            });

        let mut clicks = HashMap::new();
        let mut numbers = HashMap::new();
        let mut booleans = HashMap::new();
        let mut texts = HashMap::new();
        for (index, element) in elements.into_iter().enumerate() {
            draw_element(
                ctx,
                index,
                element,
                &mut clicks,
                &mut numbers,
                &mut booleans,
                &mut texts,
            );
        }
        {
            let mut state = state().expect("pressUI state");
            state.clicks = clicks;
            state.numbers.extend(numbers);
            state.booleans.extend(booleans);
            for (id, text) in texts {
                if let Some(value) = state.texts.get_mut(&id) {
                    value.update(text);
                }
            }
        }
        // ACP agent panel (plan §17.4): when the view enables it, the
        // transcript rides along under the press-declared elements.
        let (acp_transcript, acp_panel_open) = {
            let state = state().expect("pressUI state");
            (state.acp_transcript.clone(), state.acp_panel_open)
        };
        if acp_panel_open {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::from_black_alpha(96)))
                .show(ctx, |ui| {
                    ui.heading(RichText::new("Agent").color(Color32::LIGHT_BLUE));
                    ui.separator();
                    crate::acp::show(ui, &acp_transcript);
                });
        }
        if close_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // View functions may depend on changing state and input. Keep the
        // declarative function running without busy-spinning the CPU.
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        state()
            .map(|s| s.background.srgba())
            .unwrap_or([0.0, 0.0, 0.0, 0.0])
    }
}

fn draw_element(
    ctx: &egui::Context,
    index: usize,
    element: Element,
    clicks: &mut HashMap<String, bool>,
    numbers: &mut HashMap<String, f64>,
    booleans: &mut HashMap<String, bool>,
    texts: &mut HashMap<String, String>,
) {
    let (id, rect, color, glass) = match &element {
        Element::Panel { id, rect, color } => (id.clone(), *rect, *color, true),
        Element::Button {
            id, rect, color, ..
        }
        | Element::TextInput {
            id, rect, color, ..
        }
        | Element::Slider {
            id, rect, color, ..
        }
        | Element::Checkbox {
            id, rect, color, ..
        } => (id.clone(), *rect, *color, true),
        Element::Label {
            text, rect, color, ..
        } => (text.clone(), *rect, *color, false),
        Element::Heading { text, rect, color } => (text.clone(), *rect, *color, false),
        Element::Progress { rect, color, .. } => (format!("progress-{index}"), *rect, *color, true),
        Element::Separator { rect, color } => (format!("separator-{index}"), *rect, *color, false),
    };
    egui::Area::new(Id::new(("pressUI", id.clone(), index)))
        .fixed_pos(rect.egui().min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            ui.push_id(&id, |ui| {
                let surface = egui::Rect::from_min_size(ui.min_rect().min, rect.egui().size());
                if glass {
                    glass::Crystal {
                        rect: surface,
                        color,
                        bevel: 9.0_f32.min(rect.h * 0.24),
                        radius: 11.0_f32.min(rect.h * 0.24),
                    }
                    .paint(ui.painter());
                }

                match element {
                    Element::Panel { .. } => {}
                    Element::Label {
                        text,
                        color,
                        numeric,
                        ..
                    } => {
                        let size = if numeric { 25.0 } else { 17.0 };
                        let galley = ui.fonts(|fonts| {
                            fonts.layout_delayed_color(
                                text,
                                egui::FontId::proportional(size),
                                surface.width(),
                            )
                        });
                        let position = egui::pos2(
                            surface.left() + 2.0,
                            surface.center().y - galley.size().y * 0.5,
                        );
                        ui.painter().galley(position, galley, color.text_color());
                    }
                    Element::Heading { text, color, .. } => {
                        let galley = ui.fonts(|fonts| {
                            fonts.layout_delayed_color(
                                text,
                                egui::FontId::proportional(29.0),
                                surface.width(),
                            )
                        });
                        let position =
                            egui::pos2(surface.left(), surface.center().y - galley.size().y * 0.5);
                        ui.painter().galley(position, galley, color.text_color());
                    }
                    Element::Button {
                        id, text, color, ..
                    } => {
                        let (response, painter) =
                            ui.allocate_painter(surface.size(), egui::Sense::click());
                        if response.hovered() {
                            painter.rect_filled(response.rect, 10.0, color.energized().color32());
                        }
                        let galley = ui.fonts(|fonts| {
                            fonts.layout_no_wrap(
                                text,
                                egui::FontId::proportional(17.0),
                                color.text_color(),
                            )
                        });
                        let position = egui::pos2(
                            response.rect.center().x - galley.size().x * 0.5,
                            response.rect.center().y - galley.size().y * 0.5,
                        );
                        painter.galley(position, galley, color.text_color());
                        clicks.insert(id, response.clicked());
                    }
                    Element::TextInput {
                        id,
                        mut text,
                        color,
                        ..
                    } => {
                        let response = ui.add_sized(
                            [surface.width() - 18.0, surface.height() - 14.0],
                            egui::TextEdit::singleline(&mut text)
                                .font(egui::TextStyle::Body)
                                .text_color(color.text_color())
                                .frame(false)
                                .desired_width((rect.w - 24.0).max(20.0)),
                        );
                        if response.changed() {
                            texts.insert(id, text);
                        }
                    }
                    Element::Slider {
                        id,
                        mut value,
                        min,
                        max,
                        ..
                    } => {
                        ui.spacing_mut().slider_width = (rect.w - 20.0).max(20.0);
                        let response = ui.add_sized(
                            [surface.width() - 16.0, surface.height() - 12.0],
                            egui::Slider::new(&mut value, min..=max)
                                .show_value(true)
                                .text_color(color.text_color()),
                        );
                        if response.changed() {
                            numbers.insert(id, value);
                        }
                    }
                    Element::Checkbox {
                        id,
                        text,
                        mut checked,
                        ..
                    } => {
                        let response = ui.add_sized(
                            [surface.width() - 16.0, surface.height() - 12.0],
                            egui::Checkbox::new(
                                &mut checked,
                                RichText::new(text).size(16.0).color(color.text_color()),
                            ),
                        );
                        if response.changed() {
                            booleans.insert(id, checked);
                        }
                    }
                    Element::Progress { value, .. } => {
                        let (response, painter) =
                            ui.allocate_painter(surface.shrink(7.0).size(), egui::Sense::hover());
                        let track = response.rect;
                        painter.rect_filled(track, 6.0, Color32::from_black_alpha(72));
                        let fill_width = (track.width() * value.clamp(0.0, 1.0) as f32).max(0.0);
                        if fill_width > 0.0 {
                            painter.rect_filled(
                                egui::Rect::from_min_max(
                                    track.left_top(),
                                    egui::pos2(track.left() + fill_width, track.bottom()),
                                ),
                                6.0,
                                color.energized().color32(),
                            );
                        }
                    }
                    Element::Separator { color, .. } => {
                        let (response, painter) =
                            ui.allocate_painter(surface.size(), egui::Sense::hover());
                        let y = response.rect.center().y;
                        painter.line_segment(
                            [
                                response.rect.left_top(),
                                egui::pos2(response.rect.right(), y),
                            ],
                            egui::Stroke::new(1.0_f32, color.color32()),
                        );
                    }
                }
            });
        });
}

fn run_app(
    ctx: Arc<Context>,
    title: &str,
    width: f32,
    height: f32,
    view_name: String,
) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([width, height])
            .with_min_inner_size([320.0, 240.0])
            .with_transparent(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    let title = title.to_owned();
    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| Ok(Box::new(PressUiApp::new(cc, ctx, view_name)))),
    )
    .map_err(|error| format!("pressUI event loop failed: {error}"))
}

/// The `run` function exported to Press. It starts the UI event loop on the main thread.
/// The view function name is optional; if not provided, runs headless (one frame).
pub(crate) fn ui_run(call: &Call<'_>) -> PressResult {
    let view_name = if call.args.is_empty() {
        String::new()
    } else {
        call.require_str(0, "view name")?.to_string()
    };

    let ctx = global_context().ok_or_else(|| Error::new("no plugin context"))?;
    let (title, width, height) = {
        let state = state()?;
        (state.title.clone(), state.width, state.height)
    };

    // Headless mode: execute the view once and exit. Used by CI/containers.
    if std::env::var_os("PRESS_UI_HEADLESS").is_some() {
        if !view_name.is_empty() {
            let result = view_callback(ctx.clone(), &view_name)?;
            if let Value::Error(message) = result {
                return Err(Error::new(message));
            }
        }
        return Ok(Value::Null);
    }

    // Run the event loop on the main thread
    run_app(ctx, &title, width, height, view_name)?;
    Ok(Value::Null)
}
