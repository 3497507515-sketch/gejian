use std::path::Path;
use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

const ICON_DATA_URL_PREFIX: &str = "data:image/png;base64,";
const DEFAULT_ICON_SIZE: u32 = 96;

#[derive(Debug, Clone)]
pub struct ExtractedIcon {
    pub data_url: String,
    pub used_fallback: bool,
}

/// 返回内置默认 64×64 PNG 占位图标（内存生成，永不失败，不依赖外部文件）。
pub fn default_icon_data_url() -> &'static str {
    static DEFAULT_ICON: OnceLock<String> = OnceLock::new();
    DEFAULT_ICON.get_or_init(|| {
        let rgba = build_placeholder_rgba(DEFAULT_ICON_SIZE);
        encode_rgba_to_png_data_url(&rgba, DEFAULT_ICON_SIZE, DEFAULT_ICON_SIZE)
            .expect("placeholder PNG encoding must succeed")
    })
}

fn build_placeholder_rgba(size: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let scale = s / 64.0_f32;
    let margin = 4.0_f32 * scale;
    let radius = 12.0_f32 * scale;
    let border = 1.6_f32 * scale;
    let min_v = margin;
    let max_v = s - margin - 1.0;

    let cell_a_start = (19.0 * scale).round() as u32;
    let cell_a_end = (29.0 * scale).round() as u32;
    let cell_b_start = (34.0 * scale).round() as u32;
    let cell_b_end = (44.0 * scale).round() as u32;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;

            // 圆角矩形距离判断
            let cx = fx.clamp(min_v + radius, max_v - radius);
            let cy = fy.clamp(min_v + radius, max_v - radius);
            let dx = fx - cx;
            let dy = fy - cy;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist > radius {
                continue;
            }

            let idx = ((y * size + x) * 4) as usize;
            let is_border = dist > radius - border;
            // 中间 2x2 小方块符号表示通用应用
            let in_cell_x = (cell_a_start..=cell_a_end).contains(&x)
                || (cell_b_start..=cell_b_end).contains(&x);
            let in_cell_y = (cell_a_start..=cell_a_end).contains(&y)
                || (cell_b_start..=cell_b_end).contains(&y);

            let (r, g, b, a) = if is_border {
                (78, 102, 138, 255)
            } else if in_cell_x && in_cell_y {
                (165, 200, 250, 255)
            } else {
                (36, 48, 68, 255)
            };

            buf[idx] = r;
            buf[idx + 1] = g;
            buf[idx + 2] = b;
            buf[idx + 3] = a;
        }
    }

    buf
}

pub fn encode_rgba_to_png_data_url(rgba: &[u8], width: u32, height: u32) -> Option<String> {
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }

    let encoded = STANDARD.encode(&png_bytes);
    Some(format!("{ICON_DATA_URL_PREFIX}{encoded}"))
}

/// 从快捷方式或目标程序提取 PNG 图标；失败时降级到默认占位图标，绝不崩溃。
pub fn extract_icon_png(shortcut_path: &Path, target_path: Option<&Path>) -> ExtractedIcon {
    #[cfg(windows)]
    {
        if let Some(data_url) = win_icon::extract_shell_icon_data_url(shortcut_path, target_path) {
            return ExtractedIcon {
                data_url,
                used_fallback: false,
            };
        }
    }

    #[cfg(not(windows))]
    let _ = (shortcut_path, target_path);

    ExtractedIcon {
        data_url: default_icon_data_url().to_string(),
        used_fallback: true,
    }
}

#[cfg(windows)]
mod win_icon {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::path::Path;

    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON,
        SHGFI_LARGEICON, SHGetFileInfoW, SIIGBF_ICONONLY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
    use windows_core::HSTRING;

    use super::encode_rgba_to_png_data_url;

    /// 96×96 覆盖 60px CSS 图标在 100% / 125% / 150% 高 DPI 缩放下的物理像素清晰度，
    /// 兼顾扫描耗时与 IPC Base64 负载体积。
    const REQUESTED_ICON_PX: i32 = 96;
    const MAX_ICON_PX: i32 = 512;

    struct OwnedHdc(HDC);
    impl Drop for OwnedHdc {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
    }

    struct OwnedHbitmap(HBITMAP);
    impl Drop for OwnedHbitmap {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(self.0.0));
                }
            }
        }
    }

    struct OwnedHicon(HICON);
    impl Drop for OwnedHicon {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(self.0);
                }
            }
        }
    }

    pub fn extract_shell_icon_data_url(
        shortcut_path: &Path,
        target_path: Option<&Path>,
    ) -> Option<String> {
        // 1. 优先用 IShellItemImageFactory 对 .lnk 提取（尊重快捷方式自定义图标且支持高分辨率）
        if let Some(url) = extract_via_image_factory(shortcut_path) {
            return Some(url);
        }
        // 2. 回退到解析出的目标文件使用 IShellItemImageFactory
        if let Some(target) = target_path
            && let Some(url) = extract_via_image_factory(target)
        {
            return Some(url);
        }
        // 3. 回退到 SHGetFileInfoW + GetIconInfo
        if let Some(url) = extract_via_shgetfileinfo(shortcut_path) {
            return Some(url);
        }
        if let Some(target) = target_path
            && let Some(url) = extract_via_shgetfileinfo(target)
        {
            return Some(url);
        }
        None
    }

    fn extract_via_image_factory(path: &Path) -> Option<String> {
        let hpath = HSTRING::from(path.as_os_str());
        let factory: IShellItemImageFactory =
            unsafe { SHCreateItemFromParsingName(&hpath, None) }.ok()?;
        let hbm = unsafe {
            factory.GetImage(
                SIZE {
                    cx: REQUESTED_ICON_PX,
                    cy: REQUESTED_ICON_PX,
                },
                SIIGBF_ICONONLY,
            )
        }
        .ok()?;
        let owned = OwnedHbitmap(hbm);
        hbitmap_to_png_data_url(owned.0, None, true)
    }

    fn extract_via_shgetfileinfo(path: &Path) -> Option<String> {
        let hpath = HSTRING::from(path.as_os_str());
        let mut sfi: SHFILEINFOW = unsafe { zeroed() };
        let res = unsafe {
            SHGetFileInfoW(
                &hpath,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut sfi),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if res == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let icon = OwnedHicon(sfi.hIcon);

        let mut info: ICONINFO = unsafe { zeroed() };
        unsafe { GetIconInfo(icon.0, &mut info) }.ok()?;
        let color = OwnedHbitmap(info.hbmColor);
        let mask = OwnedHbitmap(info.hbmMask);

        if color.0.is_invalid() {
            return None;
        }

        let mask_opt = if mask.0.is_invalid() {
            None
        } else {
            Some(mask.0)
        };
        hbitmap_to_png_data_url(color.0, mask_opt, false)
    }

    fn read_dib_bgra(hdc: HDC, hbm: HBITMAP, width: i32, height: i32) -> Option<Vec<u8>> {
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // 负高度表示自上而下，避免图标倒置
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: Default::default(),
        };

        let mut buf = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = unsafe {
            GetDIBits(
                hdc,
                hbm,
                0,
                height as u32,
                Some(buf.as_mut_ptr().cast::<c_void>()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if lines == 0 {
            return None;
        }
        Some(buf)
    }

    fn hbitmap_to_png_data_url(
        hbm: HBITMAP,
        mask_hbm: Option<HBITMAP>,
        is_premultiplied: bool,
    ) -> Option<String> {
        let mut bm: BITMAP = unsafe { zeroed() };
        let got = unsafe {
            GetObjectW(
                HGDIOBJ(hbm.0),
                size_of::<BITMAP>() as i32,
                Some((&mut bm as *mut BITMAP).cast::<c_void>()),
            )
        };
        if got == 0
            || bm.bmWidth <= 0
            || bm.bmHeight <= 0
            || bm.bmWidth > MAX_ICON_PX
            || bm.bmHeight > MAX_ICON_PX
        {
            return None;
        }

        let hdc = OwnedHdc(unsafe { CreateCompatibleDC(None) });
        if hdc.0.is_invalid() {
            return None;
        }

        let mut bgra = read_dib_bgra(hdc.0, hbm, bm.bmWidth, bm.bmHeight)?;
        let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);

        if !has_alpha {
            let has_rgb = bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] != 0 || px[1] != 0 || px[2] != 0);
            if !has_rgb {
                // 全零空白位图，拒绝并触发下一级回退
                return None;
            }
            if let Some(mask) = mask_hbm
                && let Some(mask_bgra) = read_dib_bgra(hdc.0, mask, bm.bmWidth, bm.bmHeight)
            {
                for (px, mpx) in bgra
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(mask_bgra.as_chunks::<4>().0.iter())
                {
                    // Windows AND 掩码中黑色(0)表示不透明像素，白色(非0)表示透明
                    if mpx[0] == 0 && mpx[1] == 0 && mpx[2] == 0 {
                        px[3] = 255;
                    } else {
                        *px = [0, 0, 0, 0];
                    }
                }
            } else {
                for px in bgra.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
        }

        // BGRA -> 非预乘 RGBA
        let mut visible_pixels = 0usize;
        for px in bgra.as_chunks_mut::<4>().0 {
            let b = px[0];
            let g = px[1];
            let r = px[2];
            let a = px[3];
            if a == 0 {
                *px = [0, 0, 0, 0];
            } else {
                visible_pixels += 1;
                if is_premultiplied && a < 255 {
                    let a32 = u32::from(a);
                    let unpre =
                        |c: u8| -> u8 { ((u32::from(c) * 255 + (a32 / 2)) / a32).min(255) as u8 };
                    px[0] = unpre(r);
                    px[1] = unpre(g);
                    px[2] = unpre(b);
                    px[3] = a;
                } else {
                    px[0] = r;
                    px[1] = g;
                    px[2] = b;
                    px[3] = a;
                }
            }
        }

        if visible_pixels == 0 {
            return None;
        }

        encode_rgba_to_png_data_url(&bgra, bm.bmWidth as u32, bm.bmHeight as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_icon_is_valid_png_data_url() {
        let url = default_icon_data_url();
        assert!(url.starts_with(ICON_DATA_URL_PREFIX));
        let b64 = &url[ICON_DATA_URL_PREFIX.len()..];
        let bytes = STANDARD.decode(b64).expect("valid base64");
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let reader = decoder.read_info().expect("valid PNG header");
        let info = reader.info();
        assert_eq!(info.width, DEFAULT_ICON_SIZE);
        assert_eq!(info.height, DEFAULT_ICON_SIZE);
    }
}
