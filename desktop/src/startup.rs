//! The startup option is scoped to the current Windows account and executable.
//! A portable copy must never remove a different installation's startup entry.
use pos_db::{Error, Result};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP: &str = "Universal POS";

fn command() -> Result<String> {
    let exe = std::env::current_exe()?;
    let path = exe.to_str().ok_or(Error::Code("startup_failed"))?;
    Ok(format!("\"{path}\""))
}

pub fn enabled() -> bool {
    let Ok(cmd) = command() else {
        return false;
    };
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN, KEY_READ)
        .and_then(|key| key.get_value::<String, _>(APP))
        .is_ok_and(|existing| existing.eq_ignore_ascii_case(&cmd))
}

pub fn set(enable: bool) -> Result<()> {
    if enabled() == enable {
        return Ok(());
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if enable {
        let cmd = command()?;
        let (key, _) = hkcu
            .create_subkey(RUN)
            .map_err(|_| Error::Code("startup_failed"))?;
        key.set_value(APP, &cmd)
    } else {
        hkcu.open_subkey_with_flags(RUN, KEY_SET_VALUE)
            .and_then(|key| key.delete_value(APP))
    }
    .map_err(|_| Error::Code("startup_failed"))
}
