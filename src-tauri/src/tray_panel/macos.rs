use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObjectProtocol};
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSGlassEffectView, NSGlassEffectViewStyle, NSScreen, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow,
    NSWindowCollectionBehavior, NSWindowOrderingMode,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tauri::WebviewWindow;

use super::{style, CardRect, Frame};

pub fn glass() -> &'static str {
    style::GLASS
}

thread_local! {
    /// 垫在网页下面的玻璃，一块卡片一块（只在主线程上碰）。
    static GLASS: RefCell<Vec<Retained<NSView>>> = const { RefCell::new(Vec::new()) };
}

/// 不用系统窗口阴影：透明窗口的阴影按两块卡片的形状算，向下偏移、连成一片，
/// macOS 26 上还会描一圈深色边。阴影由网页给每块卡片画（窗口四周留了边距）。
pub fn init(window: &WebviewWindow) {
    let _ = window.set_shadow(false);
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        // 轻量模式下面板会销毁重建：旧窗口的玻璃挂在已销毁的视图上，丢掉，按新窗口重新垫。
        GLASS.with(|glass| glass.borrow_mut().clear());
        // `visible_on_all_workspaces` 只加 CanJoinAllSpaces，进不了别的应用的全屏 Space：
        // 在全屏应用里点托盘图标，面板会显示在别的桌面上、看不见（#9331）。
        if let Some(ns_window) = ns_window(&target) {
            ns_window.setCollectionBehavior(
                ns_window.collectionBehavior() | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
        }
    });
}

fn ns_window(window: &WebviewWindow) -> Option<&NSWindow> {
    let ptr = window.ns_window().ok()?;
    // SAFETY: 指针来自 tao，窗口存活期间有效；只在主线程上借用，不持有。
    Some(unsafe { &*ptr.cast::<NSWindow>() })
}

/// 网页透明，玻璃铺在网页下面：系统有 `NSGlassEffectView`（macOS 26+）就用它，否则用
/// Popover 材质的毛玻璃。
fn make_glass(mtm: MainThreadMarker) -> Retained<NSView> {
    if AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::initWithFrame(mtm.alloc(), NSRect::ZERO);
        glass.setStyle(NSGlassEffectViewStyle::Regular);
        glass.setCornerRadius(style::RADIUS);
        return Retained::into_super(glass);
    }
    let effect = NSVisualEffectView::initWithFrame(mtm.alloc(), NSRect::ZERO);
    effect.setMaterial(NSVisualEffectMaterial::Popover);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    // 失焦也保持毛玻璃（失焦就会隐藏，但避免弹出瞬间闪灰）
    effect.setState(NSVisualEffectState::Active);
    // 和 window-vibrancy 一样用 `setCornerRadius:`；没有这个方法时退回图层圆角。
    if effect.respondsToSelector(sel!(setCornerRadius:)) {
        // SAFETY: 上面确认过能响应，参数是 CGFloat。
        unsafe {
            let _: () = msg_send![&*effect, setCornerRadius: style::RADIUS];
        }
    } else {
        effect.setWantsLayer(true);
        // SAFETY: setWantsLayer 之后 layer 是 CALayer；只设圆角和裁切。
        unsafe {
            let layer: *mut AnyObject = msg_send![&*effect, layer];
            if !layer.is_null() {
                let _: () = msg_send![layer, setCornerRadius: style::RADIUS];
                let _: () = msg_send![layer, setMasksToBounds: true];
            }
        }
    }
    Retained::into_super(effect)
}

/// 摆好窗口（`frame` 为空 = 窗口不动）和每块玻璃，在同一个主线程回合里做完。
pub fn apply(window: &WebviewWindow, frame: Option<Frame>, _scale: f64, cards: Vec<CardRect>) {
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(ns_window) = ns_window(&target) else {
            return;
        };
        if let Some(frame) = frame {
            // AppKit 屏幕坐标的原点在主屏左下角。
            let primary_height = NSScreen::screens(mtm)
                .firstObject()
                .map_or(0.0, |screen| screen.frame().size.height);
            ns_window.setFrame_display(
                NSRect::new(
                    NSPoint::new(frame.x, primary_height - frame.y - frame.height),
                    NSSize::new(frame.width, frame.height),
                ),
                true,
            );
        }
        let Some(content) = ns_window.contentView() else {
            return;
        };
        let height = content.bounds().size.height;
        let flipped = content.isFlipped();
        GLASS.with(|glass| {
            let mut glass = glass.borrow_mut();
            while glass.len() < cards.len() {
                let view = make_glass(mtm);
                // 放在所有子视图（WKWebView）下面
                content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
                glass.push(view);
            }
            for (index, view) in glass.iter().enumerate() {
                match cards.get(index) {
                    Some(card) => {
                        let y = if flipped {
                            card.y
                        } else {
                            height - card.y - card.height
                        };
                        view.setFrame(NSRect::new(
                            NSPoint::new(card.x, y),
                            NSSize::new(card.width, card.height),
                        ));
                        if view.isHidden() {
                            // 刚出现的玻璃（展开子面板）跟着网页一起淡入
                            view.setAlphaValue(0.0);
                            view.setHidden(false);
                            // SAFETY: animator 是 NSView 的动画代理，setAlphaValue: 参数是 CGFloat。
                            unsafe {
                                let animator: *mut AnyObject = msg_send![&**view, animator];
                                if !animator.is_null() {
                                    let _: () = msg_send![animator, setAlphaValue: 1.0_f64];
                                }
                            }
                        }
                    }
                    None => view.setHidden(true),
                }
            }
        });
    });
}

/// 只改面板窗口的深浅色（`set_theme` 在 macOS 上改的是整个应用）；`None` 跟随系统。
pub fn set_dark(window: &WebviewWindow, dark: Option<bool>) {
    let target = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Some(ns_window) = ns_window(&target) else {
            return;
        };
        let appearance = dark.and_then(|dark| {
            // SAFETY: 系统常量，进程内一直有效。
            let name = unsafe {
                if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            NSAppearance::appearanceNamed(name)
        });
        ns_window.setAppearance(appearance.as_deref());
    });
}
