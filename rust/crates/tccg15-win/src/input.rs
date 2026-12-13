//! Keyboard helpers: display names for hotkeys and modifier parsing.
#![allow(dead_code)]

use crate::types::*;

pub fn vk_name(vk: u32) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x10 => "Shift".into(),
        0x11 => "Ctrl".into(),
        0x12 => "Alt".into(),
        0x13 => "Pause".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "←".into(),
        0x26 => "↑".into(),
        0x27 => "→".into(),
        0x28 => "↓".into(),
        0x2C => "PrtSc".into(),
        0x2D => "Ins".into(),
        0x2E => "Del".into(),
        0x30..=0x39 => ((b'0' + (vk - 0x30) as u8) as char).to_string(),
        0x41..=0x5A => ((b'A' + (vk - 0x41) as u8) as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6E => "Num.".into(),
        0x6F => "Num/".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x90 => "NumLock".into(),
        0x91 => "ScrollLock".into(),
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("VK{vk:02X}"),
    }
}

pub fn hotkey_label(vk: u32, modifiers: u32) -> String {
    let mut parts: Vec<String> = Vec::new();
    if modifiers & MOD_CONTROL != 0 {
        parts.push("Ctrl".into());
    }
    if modifiers & MOD_ALT != 0 {
        parts.push("Alt".into());
    }
    if modifiers & MOD_SHIFT != 0 {
        parts.push("Shift".into());
    }
    if modifiers & MOD_WIN != 0 {
        parts.push("Win".into());
    }
    parts.push(vk_name(vk));
    parts.join("+")
}

/// Convert the current key state (with the pending key) into Win32 MOD_* flags.
pub fn modifiers_from_state() -> u32 {
    let mut m = 0;
    unsafe {
        if (crate::ffi::GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0 {
            m |= MOD_CONTROL;
        }
        if (crate::ffi::GetKeyState(VK_MENU) as u16 & 0x8000) != 0 {
            m |= MOD_ALT;
        }
        if (crate::ffi::GetKeyState(VK_SHIFT) as u16 & 0x8000) != 0 {
            m |= MOD_SHIFT;
        }
        if (crate::ffi::GetKeyState(VK_LWIN) as u16 & 0x8000) != 0
            || (crate::ffi::GetKeyState(VK_RWIN) as u16 & 0x8000) != 0
        {
            m |= MOD_WIN;
        }
    }
    m
}
