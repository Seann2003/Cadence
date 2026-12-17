use crate::Result;

#[tauri::command]
pub fn dictate(window: tauri::WebviewWindow) -> Result<()> {
    let main = objc2::MainThreadMarker::new().ok_or("Dictation needs an active window.")?;
    let app = objc2_app_kit::NSApplication::sharedApplication(main);
    let action = objc2::sel!(startDictation:);
    // NSApplication can handle this action itself. Never dispatch it to a different window.
    let focused = window.is_focused().unwrap_or(false);
    #[cfg(not(test))]
    let started = focused && unsafe { app.sendAction_to_from(action, None, None) };
    #[cfg(test)]
    let started = {
        // Probe AppKit's responder chain without activating Dictation or requesting access.
        let available = unsafe { app.targetForAction(action) }.is_some();
        println!(
            "Dictation target available={available}, window focused={focused}, dispatch disabled"
        );
        false
    };
    if !started {
        return Err("Use the macOS Dictation shortcut while the message field is focused. Check System Settings → Keyboard → Dictation.".into());
    }
    Ok(())
}

use std::{
    ffi::{c_char, CStr},
    sync::Mutex,
};
use tauri::ipc::Channel;

type Voice = Channel<serde_json::Value>;
static RECORDING: Mutex<Option<(u32, Voice)>> = Mutex::new(None);

extern "C" {
    fn cadence_record(id: u32, callback: extern "C" fn(u32, i32, *const c_char));
    fn cadence_finish(id: u32, discard: bool);
}

extern "C" fn transcript(id: u32, event: i32, text: *const c_char) {
    let Ok(mut active) = RECORDING.lock() else {
        return;
    };
    let Some((current, channel)) = active.as_ref() else {
        return;
    };
    if *current != id || text.is_null() {
        return;
    }
    // Swift keeps the UTF-8 buffer alive for the duration of this call.
    let value = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    let phase = match event {
        1 => "recording",
        2 => "finishing",
        3 => "done",
        _ => "error",
    };
    let sent = channel.send(serde_json::json!({"phase":phase,"text":value}));
    if event >= 3 || sent.is_err() {
        *active = None;
        if event < 3 {
            unsafe { cadence_finish(id, true) }
        }
    }
}

#[tauri::command]
pub fn record_prompt(window: tauri::WebviewWindow, id: u32, channel: Voice) -> Result<()> {
    if cfg!(test) || !window.is_focused().unwrap_or(false) {
        return Err("Open Cadence in the foreground to record.".into());
    }
    let mut active = RECORDING.lock().unwrap();
    if active.is_some() {
        return Err("A recording is already active.".into());
    }
    *active = Some((id, channel));
    unsafe { cadence_record(id, transcript) };
    Ok(())
}

#[tauri::command]
pub fn finish_prompt(id: u32, discard: bool) {
    let mut active = RECORDING.lock().unwrap();
    if active.as_ref().is_some_and(|(current, _)| *current == id) {
        if discard {
            *active = None;
        }
        unsafe { cadence_finish(id, discard) };
    }
}

pub fn cancel() {
    if let Some((id, _)) = RECORDING.lock().unwrap().take() {
        unsafe { cadence_finish(id, true) };
    }
}
