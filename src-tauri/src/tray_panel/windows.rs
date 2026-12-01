use tauri::WebviewWindow;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, CreateRoundRectRgn, DeleteObject, SetWindowRgn,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
};

use super::{style, CardRect, Frame};

/// 整窗 Acrylic 的合成背景不遵循 SetWindowRgn，会把预留画布涂成灰色；
/// Windows 在网页卡片内绘制背景，画布本身保持透明。
pub fn glass() -> &'static str {
    style::GLASS
}

pub fn init(_window: &WebviewWindow) {}

/// 前端回报的是客户区尺寸；带阴影的无边框窗口仍有非客户区，需补回四边，
/// 否则 WebView 的右侧和底部会被裁切。坐标也按客户区原点换算，保持卡片贴住图标。
fn outer_rect(frame: Frame, scale: f64, outer: RECT, client: RECT, origin: POINT) -> RECT {
    let left = origin.x - outer.left;
    let top = origin.y - outer.top;
    let right = outer.right - origin.x - (client.right - client.left);
    let bottom = outer.bottom - origin.y - (client.bottom - client.top);
    let x = (frame.x * scale).round() as i32;
    let y = (frame.y * scale).round() as i32;
    RECT {
        left: x - left,
        top: y - top,
        right: x + (frame.width * scale).round() as i32 + right,
        bottom: y + (frame.height * scale).round() as i32 + bottom,
    }
}

fn set_client_frame(hwnd: HWND, frame: Frame, scale: f64) {
    let mut outer = RECT::default();
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: 只在窗口存活时由主线程调用；传入的矩形和坐标指针均有效。
    unsafe {
        if GetWindowRect(hwnd, &mut outer) == 0
            || GetClientRect(hwnd, &mut client) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
        {
            log::warn!("[TrayPanel] 读取 Windows 窗口边距失败");
            return;
        }
        let rect = outer_rect(frame, scale, outer, client, origin);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn card_bounds(cards: &[CardRect]) -> Option<Frame> {
    let first = cards.first()?;
    let mut left = first.x;
    let mut top = first.y;
    let mut right = first.x + first.width;
    let mut bottom = first.y + first.height;
    for card in &cards[1..] {
        left = left.min(card.x);
        top = top.min(card.y);
        right = right.max(card.x + card.width);
        bottom = bottom.max(card.y + card.height);
    }
    Some(Frame {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

/// 裁掉固定画布中没有卡片的部分，避免不可见的区域拦截鼠标。
/// 展开子面板只改 region，不改变 HWND / WebView 尺寸，避免 DWM 重用旧尺寸的画面造成闪烁。
fn set_card_region(hwnd: HWND, scale: f64, cards: &[CardRect]) -> bool {
    let Some(bounds) = card_bounds(cards) else {
        return false;
    };
    let mut outer = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: 主线程上的存活窗口；region 成功交给系统后由系统管理，失败时自行释放。
    unsafe {
        if GetWindowRect(hwnd, &mut outer) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return false;
        }
        let x = origin.x - outer.left;
        let y = origin.y - outer.top;
        let diameter = (style::RADIUS * 2.0 * scale).round() as i32;
        let region = CreateRoundRectRgn(
            x + (bounds.x * scale).round() as i32,
            y + (bounds.y * scale).round() as i32,
            x + ((bounds.x + bounds.width) * scale).round() as i32 + 1,
            y + ((bounds.y + bounds.height) * scale).round() as i32 + 1,
            diameter,
            diameter,
        );
        if region.is_null() {
            log::warn!("[TrayPanel] 创建 Windows 面板区域失败");
            false
        } else if SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
            log::warn!("[TrayPanel] 设置 Windows 面板区域失败");
            false
        } else {
            true
        }
    }
}

/// 首次弹出时一次设好位置和客户区大小，之后只更新卡片的原生可见区域。
pub fn apply(window: &WebviewWindow, frame: Option<Frame>, scale: f64, cards: Vec<CardRect>) {
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Ok(hwnd) = target.hwnd() else {
            return;
        };
        if let Some(frame) = frame {
            // SAFETY: hwnd 来自 tao，窗口存活。
            unsafe {
                let dpi = GetDpiForWindow(hwnd.0 as _);
                set_client_frame(hwnd.0 as _, frame, scale);
                // 跨到不同缩放的显示器时，WM_DPICHANGED 会改变非客户区；按新的边距再校准。
                if GetDpiForWindow(hwnd.0 as _) != dpi {
                    set_client_frame(hwnd.0 as _, frame, scale);
                }
            }
        }
        if set_card_region(hwnd.0 as _, scale, &cards) {
            // 先裁剪、再显示；不能在排队的主线程任务执行前露出整个预留画布。
            super::reveal(&target);
        }
    });
}

pub fn set_dark(window: &WebviewWindow, dark: Option<bool>) {
    let _ = window.set_theme(dark.map(|dark| {
        if dark {
            tauri::Theme::Dark
        } else {
            tauri::Theme::Light
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_visible_cards_belong_to_the_window_region() {
        let main = CardRect {
            x: 300.0,
            y: 433.0,
            width: 320.0,
            height: 327.0,
        };
        let sub = CardRect {
            x: 0.0,
            width: 300.0,
            ..main
        };
        assert_eq!(card_bounds(&[]), None);
        assert_eq!(
            card_bounds(&[main]),
            Some(Frame {
                x: 300.0,
                y: 433.0,
                width: 320.0,
                height: 327.0,
            })
        );
        assert_eq!(
            card_bounds(&[main, sub]),
            Some(Frame {
                x: 0.0,
                y: 433.0,
                width: 620.0,
                height: 327.0,
            })
        );
    }

    #[test]
    fn shadow_borders_do_not_clip_the_webview() {
        // 实际观察到的 Windows 窗口：外框 620×327，客户区仅 604×318。
        let rect = outer_rect(
            Frame {
                x: 1755.0,
                y: 1002.0,
                width: 620.0,
                height: 327.0,
            },
            1.0,
            RECT {
                left: 1755,
                top: 1002,
                right: 2375,
                bottom: 1329,
            },
            RECT {
                left: 0,
                top: 0,
                right: 604,
                bottom: 318,
            },
            POINT { x: 1763, y: 1003 },
        );
        assert_eq!((rect.left, rect.top), (1747, 1001));
        assert_eq!((rect.right, rect.bottom), (2383, 1337));
        assert_eq!(rect.right - rect.left - 16, 620);
        assert_eq!(rect.bottom - rect.top - 9, 327);
    }

    #[test]
    fn scaled_submenu_expansion_keeps_the_client_right_and_bottom_fixed() {
        // 左侧的副屏可以有负坐标；125% / 150% 下也应按客户区锚定，不能把边框重复缩放。
        for (scale, border) in [(1.25, 10), (1.5, 12)] {
            let outer = RECT {
                left: -1000,
                top: 100,
                right: 0,
                bottom: 800,
            };
            let client = RECT {
                left: 0,
                top: 0,
                right: 1000 - border * 2,
                bottom: 699 - border,
            };
            let origin = POINT {
                x: -1000 + border,
                y: 101,
            };
            let collapsed = outer_rect(
                Frame {
                    x: -500.0,
                    y: 373.0,
                    width: 320.0,
                    height: 327.0,
                },
                scale,
                outer,
                client,
                origin,
            );
            let expanded = outer_rect(
                Frame {
                    x: -800.0,
                    y: 300.0,
                    width: 620.0,
                    height: 400.0,
                },
                scale,
                outer,
                client,
                origin,
            );
            assert_eq!(collapsed.right, expanded.right);
            // 高度分别取整后可相差一个物理像素。
            assert!((collapsed.bottom - expanded.bottom).abs() <= 1);
            assert_eq!(
                expanded.right - expanded.left - border * 2,
                (620.0 * scale) as i32
            );
            assert_eq!(
                expanded.bottom - expanded.top - border - 1,
                (400.0 * scale) as i32
            );
        }
    }
}
