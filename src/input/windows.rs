use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_RETURN, VK_TAB, VK_V,
};

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Queues the whole text as Unicode key events in one call (`\n` is Return, `\t` is Tab, `\r` is
/// dropped). False if Windows refused some of them (UIPI blocks input to elevated windows).
pub fn type_text(text: &str) -> bool {
    let none = KEYBD_EVENT_FLAGS(0);
    let mut inputs = Vec::with_capacity(text.len() * 2);
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' => inputs.extend([key(VK_RETURN, 0, none), key(VK_RETURN, 0, KEYEVENTF_KEYUP)]),
            '\t' => inputs.extend([key(VK_TAB, 0, none), key(VK_TAB, 0, KEYEVENTF_KEYUP)]),
            _ => {
                let mut units = [0u16; 2];
                for &u in ch.encode_utf16(&mut units).iter() {
                    inputs.push(key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE));
                    inputs.push(key(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }
    }
    if inputs.is_empty() {
        return true;
    }
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// Ctrl+V in the focused window. `Os` if Windows refused the keys (UIPI blocks input to elevated
/// windows).
pub fn paste() -> crate::Result<()> {
    let none = KEYBD_EVENT_FLAGS(0);
    let inputs = [
        key(VK_CONTROL, 0, none),
        key(VK_V, 0, none),
        key(VK_V, 0, KEYEVENTF_KEYUP),
        key(VK_CONTROL, 0, KEYEVENTF_KEYUP),
    ];
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(crate::Error::Os("paste keys were blocked".into()));
    }
    Ok(())
}
