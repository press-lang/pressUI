//! pressUI plugin: the built-in declarative UI backend for the press language.
//!
//! A press program declares a zero-argument view function and passes its name
//! to `run("view")@pressUI`. The eframe/wgpu event loop calls that function on
//! every frame. Calls record widgets and return their previous frame's values,
//! which keeps press code declarative while preserving immediate-mode input.

pub mod acp;
mod app;
mod ffi;
mod glass;
mod model;
mod state;
mod widgets;

pub use model::Rgba;

use press_plugin::{PressPlugin, Timeout};

use crate::app::ui_run;
use crate::widgets::*;

/// Build the pressUI plugin.
pub fn plugin() -> PressPlugin {
    PressPlugin::new("pressUI", env!("CARGO_PKG_VERSION"))
        .executable("bin/pressui-plugin")
        .function("window", ui_window)
        .function("background", ui_background)
        .function("theme", ui_theme)
        .function("panel", ui_panel)
        .function("label", ui_label)
        .function("heading", ui_heading)
        .function("number", ui_number)
        .function("button", ui_button)
        .function("text_input", ui_text_input)
        .function("slider", ui_slider)
        .function("checkbox", ui_checkbox)
        .function("progress", ui_progress)
        .function("separator", ui_separator)
        .function("store", ui_store)
        .function("load", ui_load)
        .function("quit", ui_quit)
        .function("acp_update", ui_acp_update)
        .function("acp_tool", ui_acp_tool)
        .function_with_timeout("run", Timeout::None, ui_run)
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use press_plugin::{Call, Value};

    use super::*;
    use crate::ffi::{tagged, TAG_STR};
    use crate::model::Rgba;
    use crate::state::state;
    use crate::widgets::{ui_acp_tool, ui_acp_update, ui_background, ui_button};

    fn strings(values: &[&str]) -> Vec<CString> {
        values.iter().map(|s| CString::new(*s).unwrap()).collect()
    }

    fn string_value(value: &CString) -> u64 {
        tagged(TAG_STR, value.as_ptr() as u64)
    }

    #[test]
    fn acp_update_and_tool_feed_the_transcript() {
        let args = [
            Value::String("agent".to_string()),
            Value::String("Hel".to_string()),
        ];
        let call = Call { args: &args, id: 1 };
        assert!(matches!(ui_acp_update(&call), Ok(Value::Null)));
        let args = [
            Value::String("agent".to_string()),
            Value::String("lo".to_string()),
        ];
        let call = Call { args: &args, id: 1 };
        assert!(matches!(ui_acp_update(&call), Ok(Value::Null)));
        let args = [
            Value::String("build".to_string()),
            Value::String("ok".to_string()),
        ];
        let call = Call { args: &args, id: 1 };
        assert!(matches!(ui_acp_tool(&call), Ok(Value::Null)));

        let mut state = state().unwrap();
        assert_eq!(
            state.acp_transcript.entries,
            [
                acp::Entry::Agent("Hello".to_string()),
                acp::Entry::Tool {
                    title: "build".to_string(),
                    status: Some("ok".to_string()),
                },
            ]
        );
        state.acp_transcript = acp::Transcript::default();
    }

    #[test]
    fn rgba_accepts_full_srgb_and_transparency() {
        let color = Rgba::new(0.0, 127.5, 255.0, 0.0).unwrap();
        assert_eq!(color.srgba()[3], 0.0);
        assert_eq!(color.color32().a(), 0);
        assert!(Rgba::new(256.0, 0.0, 0.0, 1.0).is_err());
        assert!(Rgba::new(0.0, 0.0, 0.0, -0.1).is_err());
        assert!(Rgba::new(0.0, 0.0, 0.0, f64::NAN).is_err());
    }

    #[test]
    fn button_records_rgba_and_returns_click_state() {
        let owned = strings(&["test-button", "Press me"]);
        let args = [
            Value::String("test-button".to_string()),
            Value::String("Press me".to_string()),
            Value::Number(10.0),
            Value::Number(20.0),
            Value::Number(120.0),
            Value::Number(48.0),
            Value::Number(20.0),
            Value::Number(120.0),
            Value::Number(240.0),
            Value::Number(0.5),
        ];
        let call = Call { args: &args, id: 1 };
        let result = ui_button(&call);
        assert!(matches!(result, Ok(Value::Bool(false))));
        state().unwrap().elements.clear();
    }

    #[test]
    fn invalid_rgba_is_an_error_value_not_a_panic() {
        let args = [
            Value::Number(999.0),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::Number(1.0),
        ];
        let call = Call { args: &args, id: 1 };
        let result = ui_background(&call);
        // When called directly (not through protocol), invalid input returns PressResult::Err
        // The protocol layer would convert this to Ok(Value::Error(...))
        assert!(matches!(result, Err(_)));
    }

    #[test]
    fn wgsl_parses_and_validates() {
        let module =
            naga::front::wgsl::parse_str(include_str!("crystal.wgsl")).expect("crystal WGSL parse");
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .expect("crystal WGSL validation");
    }
}
