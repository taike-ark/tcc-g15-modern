//! New-generation Direct2D interface for TCC-G15 Modern.
//!
//! The UI owns no hardware state: it renders a snapshot and emits actions.
//! Rendering happens on demand (snapshot change, hover, input), never on a
//! continuous 60 fps loop.

pub mod render;
pub mod theme;
pub mod ui;

pub use theme::Theme;
pub use ui::{Action, HistoryRange, Page, Ui};
