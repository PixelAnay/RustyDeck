//! Keyboard input through `SendInput`, and the message loop the tray thread runs.
#![allow(unsafe_code)]

use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VIRTUAL_KEY,
};

use crate::Error;

fn key(vk: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode(unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<(), Error> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: `inputs` is a live slice of fully initialised INPUT structs and the size is that of the struct.
    // SendInput is injected into the input queue of the current desktop; it fails when another process holds the
    // foreground with higher integrity (UIPI), which is reported as an error below.
    let sent = unsafe {
        SendInput(
            inputs,
            i32::try_from(std::mem::size_of::<INPUT>()).unwrap_or(40),
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(Error::Os(format!(
            "only {sent} of {} key events were accepted (is a higher-privilege window in front?)",
            inputs.len()
        )))
    }
}

/// Press the virtual keys in order, then release them in reverse order (a chord such as Ctrl+Shift+T).
pub fn send_chord(vks: &[u16]) -> Result<(), Error> {
    let mut events: Vec<INPUT> = vks
        .iter()
        .map(|vk| key(*vk, KEYBD_EVENT_FLAGS(0)))
        .collect();
    events.extend(vks.iter().rev().map(|vk| key(*vk, KEYEVENTF_KEYUP)));
    send(&events)
}

/// Type `text` as Unicode characters, independent of the keyboard layout.
pub fn send_text(text: &str) -> Result<(), Error> {
    let mut events = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        events.push(unicode(unit, KEYBD_EVENT_FLAGS(0)));
        events.push(unicode(unit, KEYEVENTF_KEYUP));
    }
    send(&events)
}
