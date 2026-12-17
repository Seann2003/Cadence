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
