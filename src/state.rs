//! Shared runtime state: window settings, the per-frame element list, and
//! widget value stores persisted across frames.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::acp;
use crate::model::{Element, Rgba, TextState};

#[derive(Debug)]
pub(crate) struct Runtime {
    pub title: String,
    pub width: f32,
    pub height: f32,
    pub background: Rgba,
    pub theme: Rgba,
    pub elements: Vec<Element>,
    pub clicks: HashMap<String, bool>,
    pub numbers: HashMap<String, f64>,
    pub booleans: HashMap<String, bool>,
    pub texts: HashMap<String, TextState>,
    pub close_requested: bool,
    /// ACP agent transcript (§17.4): shown in the agent panel when the view
    /// enables it. Fed by `acp_update` / `acp_tool` plugin calls.
    pub acp_transcript: acp::Transcript,
    pub acp_panel_open: bool,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            title: "pressUI".to_string(),
            width: 960.0,
            height: 640.0,
            background: Rgba::new(12.0, 18.0, 32.0, 0.97).expect("default background"),
            theme: Rgba::new(58.0, 92.0, 140.0, 0.66).expect("default theme"),
            elements: Vec::new(),
            clicks: HashMap::new(),
            numbers: HashMap::new(),
            booleans: HashMap::new(),
            texts: HashMap::new(),
            close_requested: false,
            acp_transcript: acp::Transcript::default(),
            acp_panel_open: false,
        }
    }
}

fn runtime() -> &'static Mutex<Runtime> {
    static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();
    RUNTIME.get_or_init(|| Mutex::new(Runtime::default()))
}

pub(crate) fn state() -> Result<MutexGuard<'static, Runtime>, String> {
    runtime()
        .lock()
        .map_err(|_| "pressUI state lock was poisoned".to_string())
}
