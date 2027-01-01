use tauri::WebviewWindow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundEffect {
    Acrylic,
    Mica,
    Fallback,
}

impl BackgroundEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Acrylic => "acrylic",
            Self::Mica => "mica",
            Self::Fallback => "fallback",
        }
    }

    pub fn from_setting(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "acrylic" => Some(Self::Acrylic),
            "mica" => Some(Self::Mica),
            "fallback" => Some(Self::Fallback),
            _ => None,
        }
    }
}

/// 单个显示器的完整物理坐标范围（包含任务栏区域）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl MonitorRect {
    pub fn contains_point(self, x: i32, y: i32) -> bool {
        let right = self.left.saturating_add(self.width);
        let bottom = self.top.saturating_add(self.height);
        x >= self.left && x < right && y >= self.top && y < bottom
    }

    fn distance_sq_to_point(self, x: i32, y: i32) -> i128 {
        let right = self.left.saturating_add(self.width.saturating_sub(1));
        let bottom = self.top.saturating_add(self.height.saturating_sub(1));
        let cx = i128::from(x.clamp(self.left, right));
        let cy = i128::from(y.clamp(self.top, bottom));
        let dx = i128::from(x) - cx;
        let dy = i128::from(y) - cy;
        dx * dx + dy * dy
    }
}

/// 根据鼠标坐标在多显示器列表中选中包含鼠标的显示器；若均不包含则返回欧氏距离最近的显示器。
pub fn select_monitor_for_point(
    point: (i32, i32),
    monitors: &[MonitorRect],
) -> Option<MonitorRect> {
    if let Some(&hit) = monitors.iter().find(|m| m.contains_point(point.0, point.1)) {
        return Some(hit);
    }
    monitors
        .iter()
        .copied()
        .min_by_key(|m| m.distance_sq_to_point(point.0, point.1))
}

/// 按指定偏好应用窗口背景效果：先清理既有系统毛玻璃状态，再尝试应用目标效果；
/// 若当前 Windows 版本不支持指定效果则自动降级，并返回 `(实际生效效果, 降级提示)`，绝不白屏或全透明。
pub fn apply_window_background(
    window: &WebviewWindow,
    desired: BackgroundEffect,
) -> (BackgroundEffect, Option<String>) {
    #[cfg(windows)]
    {
        win_window::apply_windows_background(window, desired)
    }

    #[cfg(not(windows))]
    {
        let _ = window;
        if desired == BackgroundEffect::Fallback {
            (BackgroundEffect::Fallback, None)
        } else {
            (
                BackgroundEffect::Fallback,
                Some("当前系统不支持原生毛玻璃效果，已回退为半透明深色背景".to_string()),
            )
        }
    }
}

/// 重新判定鼠标当前所在显示器，并将无边框主窗口全屏铺满该显示器（含任务栏区域）。
pub fn position_window_to_cursor_monitor(window: &WebviewWindow) -> Option<MonitorRect> {
    #[cfg(windows)]
    {
        win_window::position_to_cursor_monitor(window)
    }

    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

#[cfg(windows)]
mod win_window {
    use std::ffi::c_void;
    use std::mem::size_of;

    use tauri::WebviewWindow;
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SetWindowPos,
    };

    use super::{BackgroundEffect, MonitorRect};

    fn get_hwnd(window: &WebviewWindow) -> Option<HWND> {
        let raw = window.hwnd().ok()?;
        Some(HWND(raw.0))
    }

    fn configure_dwm_fullscreen_attributes(hwnd: HWND) {
        let dark_mode: u32 = 1;
        let corner_pref = DWMWCP_DONOTROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                std::ptr::from_ref(&dark_mode).cast::<c_void>(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                std::ptr::from_ref(&corner_pref).cast::<c_void>(),
                size_of::<u32>() as u32,
            );
        }
    }

    pub fn apply_windows_background(
        window: &WebviewWindow,
        desired: BackgroundEffect,
    ) -> (BackgroundEffect, Option<String>) {
        if let Some(hwnd) = get_hwnd(window) {
            configure_dwm_fullscreen_attributes(hwnd);
        }

        // 先清除旧的毛玻璃状态，确保在亚克力 / 云母 / 纯色间切换立即生效且无残留
        let _ = window_vibrancy::clear_acrylic(window);
        let _ = window_vibrancy::clear_mica(window);

        match desired {
            BackgroundEffect::Acrylic => {
                if window_vibrancy::apply_acrylic(window, Some((14, 18, 28, 175))).is_ok() {
                    return (BackgroundEffect::Acrylic, None);
                }
                if window_vibrancy::apply_mica(window, Some(true)).is_ok() {
                    return (
                        BackgroundEffect::Mica,
                        Some("当前系统不支持亚克力效果，已自动回退为云母效果".to_string()),
                    );
                }
                (
                    BackgroundEffect::Fallback,
                    Some("当前系统不支持亚克力效果，已自动回退为半透明深色背景".to_string()),
                )
            }
            BackgroundEffect::Mica => {
                if window_vibrancy::apply_mica(window, Some(true)).is_ok() {
                    return (BackgroundEffect::Mica, None);
                }
                if window_vibrancy::apply_acrylic(window, Some((14, 18, 28, 175))).is_ok() {
                    return (
                        BackgroundEffect::Acrylic,
                        Some("当前系统不支持云母效果，已自动回退为亚克力效果".to_string()),
                    );
                }
                (
                    BackgroundEffect::Fallback,
                    Some("当前系统不支持云母效果，已自动回退为半透明深色背景".to_string()),
                )
            }
            BackgroundEffect::Fallback => (BackgroundEffect::Fallback, None),
        }
    }

    pub fn position_to_cursor_monitor(window: &WebviewWindow) -> Option<MonitorRect> {
        let hwnd = get_hwnd(window)?;
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor) }.ok()?;

        let hmon = unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) };
        if hmon.is_invalid() {
            return None;
        }

        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
            return None;
        }

        // rcMonitor 覆盖整块屏幕（包含任务栏区域），而非排除任务栏的 rcWork
        let rc = info.rcMonitor;
        let width = (rc.right - rc.left).max(1);
        let height = (rc.bottom - rc.top).max(1);

        let flags = SWP_NOACTIVATE | SWP_FRAMECHANGED;
        unsafe {
            // 跨不同 DPI 显示器移动时第一次触发 WM_DPICHANGED，二次校正确保精确铺满目标显示器物理边界
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rc.left,
                rc.top,
                width,
                height,
                flags,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rc.left,
                rc.top,
                width,
                height,
                flags,
            );
        }
        configure_dwm_fullscreen_attributes(hwnd);

        Some(MonitorRect {
            left: rc.left,
            top: rc.top,
            width,
            height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_monitor_matches_primary_and_negative_coord_secondary_monitors() {
        let monitors = vec![
            MonitorRect {
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            },
            MonitorRect {
                left: -2560,
                top: 0,
                width: 2560,
                height: 1440,
            },
            MonitorRect {
                left: 1920,
                top: 100,
                width: 1920,
                height: 1080,
            },
        ];

        // 鼠标在左侧负坐标副屏
        assert_eq!(
            select_monitor_for_point((-1000, 500), &monitors),
            Some(monitors[1])
        );
        // 鼠标在主屏任务栏底部
        assert_eq!(
            select_monitor_for_point((960, 1070), &monitors),
            Some(monitors[0])
        );
        // 鼠标在右侧副屏
        assert_eq!(
            select_monitor_for_point((2100, 600), &monitors),
            Some(monitors[2])
        );
        // 越界点回退最近显示器
        assert_eq!(
            select_monitor_for_point((1950, 20), &monitors),
            Some(monitors[0])
        );
    }
}
