//! Автозапуск Nyx вместе с Windows (HKCU\...\Run, без прав админа).
use std::io;
use std::path::Path;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const NAME: &str = "Nyx";

fn run_key() -> &'static str {
    // проверка установщика не трогает настоящий автозапуск
    if std::env::var_os("NYX_SETUP_ROOT").is_some() { r"Software\NyxSetupTest\Run" } else { r"Software\Microsoft\Windows\CurrentVersion\Run" }
}

fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// С Windows запускается именно этот exe (а не старая версия на Python с тем же именем).
pub fn points_to(exe: &Path) -> bool {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(run_key()).and_then(|k| k.get_value::<String, _>(NAME))
        .is_ok_and(|v| v.to_lowercase() == command(exe).to_lowercase())
}

/// Включить для этого exe или убрать, если запись его (чужую не трогаем).
pub fn set_for(exe: &Path, on: bool) -> io::Result<()> {
    if !on && !points_to(exe) {
        return Ok(());
    }
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(run_key())?;
    if on { k.set_value(NAME, &command(exe)) } else { k.delete_value(NAME) }
}

pub fn is_enabled() -> bool {
    std::env::current_exe().is_ok_and(|e| points_to(&e))
}

pub fn set_enabled(on: bool) -> io::Result<()> {
    set_for(&std::env::current_exe()?, on)
}
