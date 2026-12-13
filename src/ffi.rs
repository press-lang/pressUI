//! FFI boundary: tagged-u64 value encoding and typed argument parsing for
//! the `ui_*` plugin functions.

use std::ffi::{c_char, CStr};

use press_plugin::{Call, PressResult, Value};

use crate::model::{Rgba, Rect};
use crate::state::state;

pub(crate) const NAN_MASK: u64 = 0x7ff8_0000_0000_0000;
const TAG_MASK: u64 = 0x000f_0000_0000_0000;
const PAYLOAD_MASK: u64 = 0x0000_ffff_ffff_ffff;
pub(crate) const TAG_NULL: u64 = 1;
const TAG_BOOL_FALSE: u64 = 2;
const TAG_BOOL_TRUE: u64 = 3;
pub(crate) const TAG_STR: u64 = 4;
const TAG_ERROR: u64 = 0;
const STATUS_OK: u32 = 0;
const STATUS_ERR: u32 = 1;

pub(crate) fn number(v: f64) -> u64 {
    if v.is_nan() {
        NAN_MASK
    } else {
        v.to_bits()
    }
}

pub(crate) fn tagged(tag: u64, payload: u64) -> u64 {
    NAN_MASK | (((tag + 8) & 0xf) << 48) | (payload & PAYLOAD_MASK)
}

pub(crate) fn null() -> u64 {
    tagged(TAG_NULL, 0)
}

pub(crate) fn boolean(value: bool) -> u64 {
    tagged(if value { TAG_BOOL_TRUE } else { TAG_BOOL_FALSE }, 0)
}

fn tag(v: u64) -> u64 {
    (((v & TAG_MASK) >> 48).wrapping_sub(8)) & 0xf
}

fn is_number(v: u64) -> bool {
    v & NAN_MASK != NAN_MASK
}

pub(crate) struct Args<'a> {
    values: &'a [Value],
    at: usize,
}

impl<'a> Args<'a> {
    pub(crate) fn new(values: &'a [Value]) -> Self {
        Self { values, at: 0 }
    }

    pub(crate) fn done(&self) -> Result<(), String> {
        if self.at == self.values.len() {
            Ok(())
        } else {
            Err(format!(
                "expected {} argument(s), got {}",
                self.at,
                self.values.len()
            ))
        }
    }

    pub(crate) fn number(&mut self) -> Result<f64, String> {
        let value = self.values.get(self.at).ok_or("missing numeric argument")?;
        self.at += 1;
        match value {
            Value::Number(n) if n.is_finite() => Ok(*n),
            _ => Err(format!("argument {} must be a finite number", self.at)),
        }
    }

    pub(crate) fn string(&mut self) -> Result<String, String> {
        let value = self.values.get(self.at).ok_or("missing string argument")?;
        self.at += 1;
        match value {
            Value::String(s) => Ok(s.clone()),
            _ => Err(format!("argument {} must be a string", self.at)),
        }
    }

    pub(crate) fn boolean(&mut self) -> Result<bool, String> {
        let value = self.values.get(self.at).ok_or("missing boolean argument")?;
        self.at += 1;
        match value {
            Value::Bool(b) => Ok(*b),
            Value::Null => Ok(false),
            Value::Number(n) => Ok(*n != 0.0),
            _ => Err(format!("argument {} must be a boolean", self.at)),
        }
    }

    pub(crate) fn rect(&mut self) -> Result<Rect, String> {
        Rect::new(
            self.number()?,
            self.number()?,
            self.number()?,
            self.number()?,
        )
    }

    pub(crate) fn color(&mut self) -> Result<Rgba, String> {
        Rgba::new(
            self.number()?,
            self.number()?,
            self.number()?,
            self.number()?,
        )
    }

    pub(crate) fn color_or_theme(&mut self) -> Result<Rgba, String> {
        if self.at == self.values.len() {
            Ok(state()?.theme)
        } else {
            self.color()
        }
    }
}

pub(crate) fn ffi(call: &Call<'_>, f: impl FnOnce(&mut Args<'_>) -> Result<u64, String>) -> PressResult {
    let mut args = Args::new(call.args);
    let value = f(&mut args)?;
    args.done()?;
    Ok(Value::from_raw(value))
}

trait ValueExt {
    fn from_raw(raw: u64) -> Value;
}

impl ValueExt for Value {
    fn from_raw(raw: u64) -> Value {
        if is_number(raw) {
            Value::Number(f64::from_bits(raw))
        } else {
            match tag(raw) {
                TAG_NULL => Value::Null,
                TAG_BOOL_TRUE => Value::Bool(true),
                TAG_BOOL_FALSE => Value::Bool(false),
                TAG_STR => {
                    let pointer = (raw & PAYLOAD_MASK) as *const c_char;
                    if pointer.is_null() {
                        Value::Error("null string pointer".to_string())
                    } else {
                        unsafe { CStr::from_ptr(pointer) }
                            .to_str()
                            .map(|s| Value::String(s.to_owned()))
                            .unwrap_or_else(|_| Value::Error("invalid UTF-8".to_string()))
                    }
                }
                TAG_ERROR => {
                    let pointer = (raw & PAYLOAD_MASK) as *const c_char;
                    if pointer.is_null() {
                        Value::Error("unknown error".to_string())
                    } else {
                        unsafe { CStr::from_ptr(pointer) }
                            .to_str()
                            .map(|s| Value::Error(s.to_owned()))
                            .unwrap_or_else(|_| Value::Error("invalid UTF-8".to_string()))
                    }
                }
                _ => Value::Error("unknown value kind".to_string()),
            }
        }
    }
}

macro_rules! press_fn {
    ($name:ident, $body:expr) => {
        pub(crate) fn $name(call: &::press_plugin::Call<'_>) -> ::press_plugin::PressResult {
            $crate::ffi::ffi(call, $body)
        }
    };
}

pub(crate) use press_fn;
