//! Hand-written Win32 / COM / WMI / Direct2D bindings for TCC-G15 Modern.
//!
//! There are **no external crates**: this module is the complete platform
//! surface used by the application.

#![allow(non_snake_case)]

#[macro_use]
pub mod types;

pub mod com;
pub mod d2d;
pub mod dib;
pub mod dwrite;
pub mod ffi;
pub mod gdiplus;
pub mod gui;
pub mod input;
pub mod shell;
pub mod sys;
pub mod wmi;
