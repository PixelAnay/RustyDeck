//! Start with Windows: one value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. No admin rights.
#![allow(unsafe_code)]

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

use crate::Error;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

struct Key(HKEY);

impl Key {
    fn open(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<Self, Error> {
        let path = HSTRING::from(RUN_KEY);
        let mut key = HKEY::default();
        // SAFETY: `path` is a live HSTRING; `key` is a valid out pointer; the other optional arguments are null.
        let r = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &path,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                access,
                None,
                &mut key,
                None,
            )
        };
        if r == ERROR_SUCCESS {
            Ok(Self(key))
        } else {
            Err(Error::Os(format!("cannot open the Run key ({})", r.0)))
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `Key::open` and is closed exactly once here.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// The command stored under `name`, or `None` when autostart is off.
pub fn get(name: &str) -> Result<Option<String>, Error> {
    let key = Key::open(KEY_QUERY_VALUE)?;
    let name = HSTRING::from(name);
    let mut kind = windows::Win32::System::Registry::REG_VALUE_TYPE(0);
    let mut len: u32 = 0;
    // SAFETY: first call only asks for the size; `name` is live and the out pointers are valid locals.
    let r = unsafe { RegQueryValueExW(key.0, &name, None, Some(&mut kind), None, Some(&mut len)) };
    if r == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if r != ERROR_SUCCESS || kind != REG_SZ {
        return Err(Error::Os(format!("cannot read the Run value ({})", r.0)));
    }
    let mut buf = vec![0_u16; (len as usize).div_ceil(2)];
    let mut byte_len = u32::try_from(buf.len() * 2).unwrap_or(len);
    // SAFETY: `buf` holds `byte_len` writable bytes; the pointer is cast to bytes for the API.
    let r = unsafe {
        RegQueryValueExW(
            key.0,
            &name,
            None,
            None,
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut byte_len),
        )
    };
    if r != ERROR_SUCCESS {
        return Err(Error::Os(format!("cannot read the Run value ({})", r.0)));
    }
    buf.truncate(byte_len as usize / 2);
    while buf.last() == Some(&0) {
        buf.pop();
    }
    Ok(Some(String::from_utf16_lossy(&buf)))
}

/// Set (`Some(command)`) or remove (`None`) the value `name`.
pub fn set(name: &str, command: Option<&str>) -> Result<(), Error> {
    let key = Key::open(KEY_SET_VALUE)?;
    let name = HSTRING::from(name);
    match command {
        Some(cmd) => {
            let mut wide: Vec<u16> = cmd.encode_utf16().collect();
            wide.push(0);
            // SAFETY: reinterprets the UTF-16 buffer as bytes; length and lifetime are those of `wide`.
            let bytes =
                unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
            // SAFETY: `name` and `bytes` are live for the call and the key has KEY_SET_VALUE access.
            let r = unsafe { RegSetValueExW(key.0, &name, None, REG_SZ, Some(bytes)) };
            if r == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(Error::Os(format!("cannot write the Run value ({})", r.0)))
            }
        }
        None => {
            // SAFETY: `name` is a live HSTRING and the key has KEY_SET_VALUE access.
            let r = unsafe { RegDeleteValueW(key.0, &name) };
            if r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                Err(Error::Os(format!("cannot remove the Run value ({})", r.0)))
            }
        }
    }
}
