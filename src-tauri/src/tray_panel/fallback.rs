use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

use super::{style, CardRect, Frame};

pub fn glass() -> &'static str {
    style::GLASS
}

pub fn init(_window: &WebviewWindow) {}

pub fn apply(window: &WebviewWindow, frame: Option<Frame>, scale: f64, _cards: Vec<CardRect>) {
    let Some(frame) = frame else {
        return;
    };
    let _ = window.set_size(PhysicalSize::new(
        (frame.width * scale).round() as u32,
        (frame.height * scale).round() as u32,
    ));
    let _ = window.set_position(PhysicalPosition::new(
        (frame.x * scale).round() as i32,
        (frame.y * scale).round() as i32,
    ));
}

/// GTK 的主题是整个应用的，面板只靠网页自己的配色。
pub fn set_dark(_window: &WebviewWindow, _dark: Option<bool>) {}
