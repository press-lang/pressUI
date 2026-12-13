//! `ui_*` widget functions: each records elements or updates widget state
//! for the current frame.

use crate::acp;
use crate::ffi::{boolean, null, number, tagged, press_fn, Args, TAG_STR};
use crate::model::{format_number, Element, TextState};
use crate::state::state;

press_fn!(ui_window, |args: &mut Args<'_>| {
    let title = args.string()?;
    let width = args.number()?;
    let height = args.number()?;
    if width <= 0.0 || height <= 0.0 || !width.is_finite() || !height.is_finite() {
        return Err("window width and height must be positive".to_string());
    }
    let mut state = state()?;
    state.title = title;
    state.width = width as f32;
    state.height = height as f32;
    Ok(null())
});

press_fn!(ui_background, |args: &mut Args<'_>| {
    let color = args.color()?;
    state()?.background = color;
    Ok(null())
});

press_fn!(ui_theme, |args: &mut Args<'_>| {
    let color = args.color()?;
    state()?.theme = color;
    Ok(null())
});

press_fn!(ui_panel, |args: &mut Args<'_>| {
    let id = args.string()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    state()?.elements.push(Element::Panel { id, rect, color });
    Ok(null())
});

press_fn!(ui_label, |args: &mut Args<'_>| {
    let text = args.string()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    state()?.elements.push(Element::Label {
        text,
        rect,
        color,
        numeric: false,
    });
    Ok(null())
});

press_fn!(ui_heading, |args: &mut Args<'_>| {
    let text = args.string()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    state()?
        .elements
        .push(Element::Heading { text, rect, color });
    Ok(null())
});

press_fn!(ui_number, |args: &mut Args<'_>| {
    let value = args.number()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    state()?.elements.push(Element::Label {
        text: format_number(value),
        rect,
        color,
        numeric: true,
    });
    Ok(number(value))
});

press_fn!(ui_button, |args: &mut Args<'_>| {
    let id = args.string()?;
    let text = args.string()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    let mut state = state()?;
    let clicked = state.clicks.get(&id).copied().unwrap_or(false);
    state.elements.push(Element::Button {
        id,
        text,
        rect,
        color,
    });
    Ok(boolean(clicked))
});

press_fn!(ui_text_input, |args: &mut Args<'_>| {
    let id = args.string()?;
    let initial = args.string()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    let mut state = state()?;
    let (pointer, text_value) = {
        let text = state
            .texts
            .entry(id.clone())
            .or_insert_with(|| TextState::new(initial));
        (text.pointer(), text.value.clone())
    };
    state.elements.push(Element::TextInput {
        id,
        text: text_value,
        rect,
        color,
    });
    Ok(tagged(TAG_STR, pointer as u64))
});

press_fn!(ui_slider, |args: &mut Args<'_>| {
    let id = args.string()?;
    let initial = args.number()?;
    let min = args.number()?;
    let max = args.number()?;
    if min >= max {
        return Err("slider min must be less than max".to_string());
    }
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    let mut state = state()?;
    let value = state
        .numbers
        .get(&id)
        .copied()
        .unwrap_or(initial)
        .clamp(min, max);
    state.elements.push(Element::Slider {
        id,
        value,
        min,
        max,
        rect,
        color,
    });
    Ok(number(value))
});

press_fn!(ui_checkbox, |args: &mut Args<'_>| {
    let id = args.string()?;
    let text = args.string()?;
    let initial = args.boolean()?;
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    let mut state = state()?;
    let checked = state.booleans.get(&id).copied().unwrap_or(initial);
    state.elements.push(Element::Checkbox {
        id,
        text,
        checked,
        rect,
        color,
    });
    Ok(boolean(checked))
});

press_fn!(ui_progress, |args: &mut Args<'_>| {
    let value = args.number()?;
    if !(0.0..=1.0).contains(&value) {
        return Err("progress value must be in 0..1".to_string());
    }
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    state()?
        .elements
        .push(Element::Progress { value, rect, color });
    Ok(number(value))
});

press_fn!(ui_separator, |args: &mut Args<'_>| {
    let rect = args.rect()?;
    let color = args.color_or_theme()?;
    state()?.elements.push(Element::Separator { rect, color });
    Ok(null())
});

press_fn!(ui_store, |args: &mut Args<'_>| {
    let key = args.string()?;
    let value = args.number()?;
    state()?.numbers.insert(key, value);
    Ok(number(value))
});

press_fn!(ui_load, |args: &mut Args<'_>| {
    let key = args.string()?;
    let default = args.number()?;
    let value = state()?.numbers.get(&key).copied().unwrap_or(default);
    Ok(number(value))
});

press_fn!(ui_quit, |_args: &mut Args<'_>| {
    state()?.close_requested = true;
    Ok(null())
});

/// ACP consumer surface (plan §17.4): press code feeds agent session updates
/// into the transcript and toggles the agent panel. `acp_update(kind, text)`
/// with kind in {"user", "agent", "tool_call", "tool", "agent_panel"};
/// `acp_tool(title, status)` records a finished tool call.
press_fn!(ui_acp_update, |args: &mut Args<'_>| {
    let kind = args.string()?;
    let text = args.string()?;
    let mut state = state()?;
    match kind.as_str() {
        "user" => state
            .acp_transcript
            .apply(acp::SessionUpdate::UserChunk(text)),
        "agent" => state
            .acp_transcript
            .apply(acp::SessionUpdate::AgentChunk(text)),
        "tool_call" => state
            .acp_transcript
            .apply(acp::SessionUpdate::ToolCall { title: text }),
        "tool" => state.acp_transcript.apply(acp::SessionUpdate::ToolDone {
            title: text,
            status: "done".to_string(),
        }),
        "agent_panel" => state.acp_panel_open = text != "0" && !text.is_empty(),
        other => return Err(format!("acp_update: unknown kind `{other}`")),
    }
    Ok(null())
});

press_fn!(ui_acp_tool, |args: &mut Args<'_>| {
    let title = args.string()?;
    let status = args.string()?;
    state()?
        .acp_transcript
        .apply(acp::SessionUpdate::ToolDone { title, status });
    Ok(null())
});
