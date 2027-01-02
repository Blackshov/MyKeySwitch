use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HGDIOBJ,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO,
};

static FLAGS: include_dir::Dir<'_> = include_dir::include_dir!("$CARGO_MANIFEST_DIR/assets/flags");

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity((bytes.len() + 2) / 3 * 4);
    let mut chunks = bytes.chunks_exact(3);
    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | chunk[2] as u32;
        output.push(TABLE[((n >> 18) & 63) as usize] as char);
        output.push(TABLE[((n >> 12) & 63) as usize] as char);
        output.push(TABLE[((n >> 6) & 63) as usize] as char);
        output.push(TABLE[(n & 63) as usize] as char);
    }
    match chunks.remainder() {
        [first] => {
            let n = (*first as u32) << 16;
            output.push(TABLE[((n >> 18) & 63) as usize] as char);
            output.push(TABLE[((n >> 12) & 63) as usize] as char);
            output.push('=');
            output.push('=');
        }
        [first, second] => {
            let n = ((*first as u32) << 16) | ((*second as u32) << 8);
            output.push(TABLE[((n >> 18) & 63) as usize] as char);
            output.push(TABLE[((n >> 12) & 63) as usize] as char);
            output.push(TABLE[((n >> 6) & 63) as usize] as char);
            output.push('=');
        }
        _ => {}
    }
    output
}

/// Embedded flag PNG as a data URL for the web UI. Falls back to the globe.
pub fn flag_data_url(country: Option<&str>) -> String {
    let file = country
        .map(|code| format!("{}.png", code.to_ascii_lowercase()))
        .unwrap_or_else(|| "_globe.png".to_string());
    let bytes = FLAGS
        .get_file(&file)
        .map(|file| file.contents())
        .or_else(|| FLAGS.get_file("_globe.png").map(|file| file.contents()));
    match bytes {
        Some(bytes) => format!("data:image/png;base64,{}", base64_encode(bytes)),
        None => String::new(),
    }
}

pub struct FlagCache {
    icons: HashMap<(String, u32), HICON>,
}

impl Default for FlagCache {
    fn default() -> Self {
        Self::new()
    }
}

impl FlagCache {
    pub fn new() -> Self {
        Self {
            icons: HashMap::new(),
        }
    }

    pub fn icon_for(&mut self, country: Option<&str>, size: u32) -> HICON {
        let size = size.clamp(16, 256);
        let file = country
            .map(|code| format!("{}.png", code.to_ascii_lowercase()))
            .unwrap_or_else(|| "_globe.png".to_string());
        let key = (file.clone(), size);
        if let Some(icon) = self.icons.get(&key) {
            return *icon;
        }

        let mut resolved = file.clone();
        let mut bytes = FLAGS.get_file(&resolved).map(|file| file.contents());
        if bytes.is_none() {
            resolved = "_globe.png".to_string();
            bytes = FLAGS.get_file(&resolved).map(|file| file.contents());
        }
        let Some(bytes) = bytes else {
            crate::log::error("no embedded flag assets found");
            return null_mut();
        };

        let icon = match decode_png(bytes) {
            Ok(image) => make_icon(&image, size),
            Err(err) => {
                crate::log::error(&format!("flag {resolved} decode failed: {err}"));
                null_mut()
            }
        };
        if !icon.is_null() {
            self.icons.insert((file, size), icon);
        }
        icon
    }

    pub fn letters_icon(&mut self, letters: &str, size: u32) -> HICON {
        let size = size.clamp(16, 256);
        let letters = letters.to_ascii_uppercase();
        let key = (format!("@letters-{letters}"), size);
        if let Some(icon) = self.icons.get(&key) {
            return *icon;
        }
        let icon = make_letters_icon(&letters, size);
        if !icon.is_null() {
            self.icons.insert(key, icon);
        }
        icon
    }

    pub fn destroy_all(&mut self) {
        for (_, icon) in self.icons.drain() {
            unsafe {
                DestroyIcon(icon);
            }
        }
    }
}

impl Drop for FlagCache {
    fn drop(&mut self) {
        self.destroy_all();
    }
}

fn decode_png(bytes: &[u8]) -> anyhow::Result<image::RgbaImage> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?;
    Ok(image.to_rgba8())
}

fn make_icon(source: &image::RgbaImage, size: u32) -> HICON {
    let size = size as i32;
    let margin = (size / 12).max(2);
    let target_width = (size - margin * 2).max(8);
    let target_height = (target_width * 3 / 4).max(6);
    let resized = image::imageops::resize(
        source,
        target_width as u32,
        target_height as u32,
        image::imageops::FilterType::Lanczos3,
    );
    let mut canvas =
        image::RgbaImage::from_pixel(size as u32, size as u32, image::Rgba([0, 0, 0, 0]));
    let x = (size - target_width) / 2;
    let y = (size - target_height) / 2;
    image::imageops::overlay(&mut canvas, &resized, x as i64, y as i64);
    draw_border(&mut canvas, x, y, target_width, target_height);
    image_to_icon(&canvas)
}

const GLYPHS: [(char, [&str; 7]); 26] = [
    (
        'A',
        [
            "01110", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
    ),
    (
        'B',
        [
            "11110", "10001", "10001", "11110", "10001", "10001", "11110",
        ],
    ),
    (
        'C',
        [
            "01110", "10001", "10000", "10000", "10000", "10001", "01110",
        ],
    ),
    (
        'D',
        [
            "11110", "10001", "10001", "10001", "10001", "10001", "11110",
        ],
    ),
    (
        'E',
        [
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ],
    ),
    (
        'F',
        [
            "11111", "10000", "10000", "11110", "10000", "10000", "10000",
        ],
    ),
    (
        'G',
        [
            "01110", "10001", "10000", "10111", "10001", "10001", "01111",
        ],
    ),
    (
        'H',
        [
            "10001", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
    ),
    (
        'I',
        [
            "01110", "00100", "00100", "00100", "00100", "00100", "01110",
        ],
    ),
    (
        'J',
        [
            "00111", "00010", "00010", "00010", "00010", "10010", "01100",
        ],
    ),
    (
        'K',
        [
            "10001", "10010", "10100", "11000", "10100", "10010", "10001",
        ],
    ),
    (
        'L',
        [
            "10000", "10000", "10000", "10000", "10000", "10000", "11111",
        ],
    ),
    (
        'M',
        [
            "10001", "11011", "10101", "10101", "10001", "10001", "10001",
        ],
    ),
    (
        'N',
        [
            "10001", "11001", "10101", "10011", "10001", "10001", "10001",
        ],
    ),
    (
        'O',
        [
            "01110", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
    ),
    (
        'P',
        [
            "11110", "10001", "10001", "11110", "10000", "10000", "10000",
        ],
    ),
    (
        'Q',
        [
            "01110", "10001", "10001", "10001", "10101", "10010", "01101",
        ],
    ),
    (
        'R',
        [
            "11110", "10001", "10001", "11110", "10100", "10010", "10001",
        ],
    ),
    (
        'S',
        [
            "01111", "10000", "10000", "01110", "00001", "00001", "11110",
        ],
    ),
    (
        'T',
        [
            "11111", "00100", "00100", "00100", "00100", "00100", "00100",
        ],
    ),
    (
        'U',
        [
            "10001", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
    ),
    (
        'V',
        [
            "10001", "10001", "10001", "10001", "10001", "01010", "00100",
        ],
    ),
    (
        'W',
        [
            "10001", "10001", "10001", "10101", "10101", "10101", "01010",
        ],
    ),
    (
        'X',
        [
            "10001", "10001", "01010", "00100", "01010", "10001", "10001",
        ],
    ),
    (
        'Y',
        [
            "10001", "10001", "01010", "00100", "00100", "00100", "00100",
        ],
    ),
    (
        'Z',
        [
            "11111", "00001", "00010", "00100", "01000", "10000", "11111",
        ],
    ),
];

fn glyph(ch: char) -> Option<[&'static str; 7]> {
    GLYPHS
        .iter()
        .find(|(candidate, _)| *candidate == ch)
        .map(|(_, rows)| *rows)
}

fn make_letters_icon(letters: &str, size: u32) -> HICON {
    let size_i = size as i32;
    let mut canvas = image::RgbaImage::from_pixel(size, size, image::Rgba([0, 0, 0, 0]));
    let radius = (size_i / 6).max(3);
    let background = if letters.starts_with('R') {
        image::Rgba([196u8, 44u8, 38u8, 245u8])
    } else {
        image::Rgba([36u8, 74u8, 148u8, 245u8])
    };
    for y in 0..size_i {
        for x in 0..size_i {
            let dx = if x < radius {
                radius - x
            } else if x >= size_i - radius {
                x - (size_i - radius - 1)
            } else {
                0
            };
            let dy = if y < radius {
                radius - y
            } else if y >= size_i - radius {
                y - (size_i - radius - 1)
            } else {
                0
            };
            if dx * dx + dy * dy <= radius * radius {
                canvas.put_pixel(x as u32, y as u32, background);
            }
        }
    }

    let chars: Vec<char> = letters.chars().take(2).collect();
    if chars.is_empty() {
        return null_mut();
    }
    let scale = (size_i / 16).max(1);
    let glyph_width = 5 * scale;
    let glyph_height = 7 * scale;
    let spacing = scale;
    let total_width = glyph_width * chars.len() as i32 + spacing * (chars.len() as i32 - 1);
    let start_x = (size_i - total_width) / 2;
    let start_y = (size_i - glyph_height) / 2;
    for (index, ch) in chars.iter().enumerate() {
        let Some(rows) = glyph(*ch) else {
            continue;
        };
        let origin_x = start_x + index as i32 * (glyph_width + spacing);
        for (row, line) in rows.iter().enumerate() {
            for (col, pixel) in line.chars().enumerate() {
                if pixel != '1' {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = origin_x + col as i32 * scale + dx;
                        let y = start_y + row as i32 * scale + dy;
                        if x >= 0 && y >= 0 && x < size_i && y < size_i {
                            canvas.put_pixel(x as u32, y as u32, image::Rgba([255, 255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
    image_to_icon(&canvas)
}

fn image_to_icon(canvas: &image::RgbaImage) -> HICON {
    let size = canvas.width() as i32;
    let mut pixels = vec![0u32; (size * size) as usize];
    for (index, pixel) in canvas.pixels().enumerate() {
        let alpha = pixel[3] as u32;
        let red = (pixel[0] as u32 * alpha + 127) / 255;
        let green = (pixel[1] as u32 * alpha + 127) / 255;
        let blue = (pixel[2] as u32 * alpha + 127) / 255;
        pixels[index] = (alpha << 24) | (red << 16) | (green << 8) | blue;
    }

    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: (size * size * 4) as u32,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = null_mut();
        let color = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            if !color.is_null() {
                DeleteObject(color as HGDIOBJ);
            }
            crate::log::error("CreateDIBSection failed");
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());

        // The AND mask is a 1bpp bitmap whose rows are DWORD-aligned. Set bits for
        // transparent pixels so the icon also works without alpha-channel support.
        let mask_stride = (size as usize).div_ceil(32) * 4;
        let mut mask_bits = vec![0u8; mask_stride * size as usize];
        for y in 0..size as usize {
            for x in 0..size as usize {
                if canvas.get_pixel(x as u32, y as u32)[3] == 0 {
                    mask_bits[y * mask_stride + x / 8] |= 1 << (7 - x % 8);
                }
            }
        }
        let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as *const c_void);
        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&icon_info);
        DeleteObject(color as HGDIOBJ);
        if !mask.is_null() {
            DeleteObject(mask as HGDIOBJ);
        }
        if icon.is_null() {
            crate::log::error("CreateIconIndirect failed");
        }
        icon
    }
}

fn draw_border(canvas: &mut image::RgbaImage, x: i32, y: i32, width: i32, height: i32) {
    let border = image::Rgba([70u8, 82u8, 98u8, 120]);
    let left = x.max(0) as u32;
    let top = y.max(0) as u32;
    let right = (x + width - 1).max(0) as u32;
    let bottom = (y + height - 1).max(0) as u32;
    for px in left..=right.min(canvas.width().saturating_sub(1)) {
        for py in [top, bottom] {
            if py < canvas.height() {
                canvas.put_pixel(px, py, border);
            }
        }
    }
    for py in top..=bottom.min(canvas.height().saturating_sub(1)) {
        for px in [left, right] {
            if px < canvas.width() {
                canvas.put_pixel(px, py, border);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_flags_are_64_by_48() {
        for name in ["ru.png", "us.png", "de.png", "ua.png", "_globe.png"] {
            let file = FLAGS
                .get_file(name)
                .unwrap_or_else(|| panic!("missing {name}"));
            let image = decode_png(file.contents()).expect("decodable png");
            assert_eq!(image.dimensions(), (64, 48), "{name}");
        }
    }

    #[test]
    fn ukraine_flag_has_blue_and_yellow_bands() {
        let file = FLAGS.get_file("ua.png").expect("ua flag");
        let image = decode_png(file.contents()).expect("decodable png");
        let top = image.get_pixel(32, 8);
        let bottom = image.get_pixel(32, 40);
        assert!(
            top[2] > 150 && top[0] < 40,
            "top band should be blue, got {top:?}"
        );
        assert!(
            bottom[0] > 200 && bottom[1] > 150 && bottom[2] < 40,
            "bottom band should be yellow, got {bottom:?}"
        );
    }

    #[test]
    fn creates_tray_icon_from_flag() {
        let file = FLAGS.get_file("ru.png").expect("ru flag");
        let image = decode_png(file.contents()).expect("decodable png");
        let icon = make_icon(&image, 32);
        assert!(!icon.is_null());
        unsafe {
            DestroyIcon(icon);
        }
    }

    #[test]
    fn creates_letter_icons_for_any_language_code() {
        assert_eq!(glyph('A').map(|rows| rows[0]), Some("01110"));
        assert_eq!(glyph('Z').map(|rows| rows[6]), Some("11111"));
        for letters in ["RU", "EN", "DE", "UA", "FR", "PL", "UK"] {
            let icon = make_letters_icon(letters, 32);
            assert!(!icon.is_null(), "letters icon for {letters}");
            unsafe {
                DestroyIcon(icon);
            }
        }
    }
}
