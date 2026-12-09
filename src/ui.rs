use fast_image_resize::Resizer;

use crate::app::{App, Mode};
use crate::transform::render_image;

pub fn render_frame(app: &App, win_w: u32, win_h: u32, buf: &mut [u32], resizer: &mut Resizer) {
    if win_w == 0 || win_h == 0 {
        return;
    }

    if let Some(img) = app.current_image() {
        render_image(&img, &app.transform, win_w, win_h, buf, resizer);
    } else {
        buf.fill(0x00141414);
        let msg = if let Some(err) = app.current_error() {
            format!("Error: {}", err)
        } else if app.filtered_indices.is_empty() {
            "No matching images".to_string()
        } else {
            "Loading...".to_string()
        };
        let x = (win_w as i32 / 2 - (msg.len() as i32 * 4)).max(8);
        let y = (win_h as i32 / 2 - 4).max(8);
        draw_text(buf, win_w, win_h, x, y, &msg, 0x00CCCCCC);
    }

    // Draw EXIF / Info HUD if toggled
    if app.show_info {
        if let Some(img) = app.current_image() {
            let mut lines = vec![format!(
                "{}x{} | {:.1} KB",
                img.width,
                img.height,
                img.file_size as f64 / 1024.0
            )];
            if let Some(ref m) = img.exif.camera_model {
                lines.push(format!("Cam: {}", m));
            }
            let mut exposure_parts = Vec::new();
            if let Some(ref fl) = img.exif.focal_length {
                exposure_parts.push(fl.clone());
            }
            if let Some(ref fn_) = img.exif.f_number {
                exposure_parts.push(fn_.clone());
            }
            if let Some(ref et) = img.exif.exposure_time {
                exposure_parts.push(et.clone());
            }
            if let Some(ref iso) = img.exif.iso {
                exposure_parts.push(iso.clone());
            }
            if !exposure_parts.is_empty() {
                lines.push(exposure_parts.join("  "));
            }
            if let Some(ref dt) = img.exif.date_time {
                lines.push(format!("Date: {}", dt));
            }

            let box_w = lines.iter().map(|l| l.len()).max().unwrap_or(10) as i32 * 8 + 16;
            let box_h = lines.len() as i32 * 14 + 12;
            fill_rect(buf, win_w, win_h, 12, 12, box_w, box_h, 0x001E1E24);
            for (i, line) in lines.iter().enumerate() {
                draw_text(buf, win_w, win_h, 20, 18 + i as i32 * 14, line, 0x00E0E0E0);
            }
        }
    }

    // Draw bottom status bar
    let bar_h = 22;
    let bar_y = win_h as i32 - bar_h;
    if bar_y >= 0 {
        fill_rect(buf, win_w, win_h, 0, bar_y, win_w as i32, bar_h, 0x001A1A20);
        let status_text = match app.mode {
            Mode::Filter => format!("/{}", app.filter_query),
            Mode::ConfirmDelete => "Delete file? [y/N]".to_string(),
            Mode::Normal => {
                if let Some(ref msg) = app.status_message {
                    msg.clone()
                } else {
                    let name = app
                        .current_path()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "-".to_string());
                    let total = app.filtered_indices.len();
                    let cur = if total == 0 { 0 } else { app.cursor + 1 };
                    let mark = app
                        .current_path()
                        .map(|p| if app.marked.contains(p) { " [MARKED]" } else { "" })
                        .unwrap_or("");
                    let zoom_str = if app.transform.fit_mode {
                        "FIT".to_string()
                    } else {
                        format!("{}%", (app.transform.zoom * 100.0).round() as u32)
                    };
                    format!("[{}/{}] {}  ({}){}", cur, total, name, zoom_str, mark)
                }
            }
        };
        draw_text(buf, win_w, win_h, 8, bar_y + 7, &status_text, 0x00D8DEE9);
    }
}

fn fill_rect(buf: &mut [u32], win_w: u32, win_h: u32, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = (x + w).min(win_w as i32).max(0) as u32;
    let y1 = (y + h).min(win_h as i32).max(0) as u32;
    for py in y0..y1 {
        let row = (py * win_w) as usize;
        for px in x0..x1 {
            buf[row + px as usize] = color;
        }
    }
}

fn draw_text(buf: &mut [u32], win_w: u32, win_h: u32, x: i32, y: i32, text: &str, color: u32) {
    let mut cx = x;
    for ch in text.chars() {
        draw_char(buf, win_w, win_h, cx, y, ch, color);
        cx += 8;
    }
}

fn draw_char(buf: &mut [u32], win_w: u32, win_h: u32, x: i32, y: i32, ch: char, color: u32) {
    let glyph = match ch {
        'A'..='Z' | 'a'..='z' | '0'..='9' | ' '..='/' | ':'..='@' | '['..='`' | '{'..='~' => {
            basic_glyph(ch)
        }
        _ => [0x7E, 0x81, 0x81, 0x81, 0x81, 0x81, 0x7E, 0x00],
    };
    for (row, bits) in glyph.iter().enumerate() {
        let py = y + row as i32;
        if py < 0 || py >= win_h as i32 {
            continue;
        }
        for col in 0..8 {
            if (bits >> (7 - col)) & 1 == 1 {
                let px = x + col;
                if px >= 0 && px < win_w as i32 {
                    buf[(py as u32 * win_w + px as u32) as usize] = color;
                }
            }
        }
    }
}

/// Minimal 8x8 bitmap font for ASCII characters.
fn basic_glyph(ch: char) -> [u8; 8] {
    match ch {
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        '!' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00],
        '"' => [0x6C, 0x6C, 0x48, 0x00, 0x00, 0x00, 0x00, 0x00],
        '#' => [0x6C, 0xFE, 0x6C, 0x6C, 0xFE, 0x6C, 0x00, 0x00],
        '%' => [0xC6, 0xCC, 0x18, 0x30, 0x66, 0xC6, 0x00, 0x00],
        '(' => [0x18, 0x30, 0x60, 0x60, 0x60, 0x30, 0x18, 0x00],
        ')' => [0x60, 0x30, 0x18, 0x18, 0x18, 0x30, 0x60, 0x00],
        '+' => [0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30],
        '-' => [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00],
        '/' => [0x06, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0x00, 0x00],
        '0' => [0x7C, 0xC6, 0xCE, 0xD6, 0xE6, 0xC6, 0x7C, 0x00],
        '1' => [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00],
        '2' => [0x7C, 0xC6, 0x06, 0x1C, 0x30, 0x60, 0xFE, 0x00],
        '3' => [0x7C, 0xC6, 0x06, 0x3C, 0x06, 0xC6, 0x7C, 0x00],
        '4' => [0x1C, 0x3C, 0x6C, 0xCC, 0xFE, 0x0C, 0x0C, 0x00],
        '5' => [0xFE, 0xC0, 0xFC, 0x06, 0x06, 0xC6, 0x7C, 0x00],
        '6' => [0x38, 0x60, 0xC0, 0xFC, 0xC6, 0xC6, 0x7C, 0x00],
        '7' => [0xFE, 0xC6, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x00],
        '8' => [0x7C, 0xC6, 0xC6, 0x7C, 0xC6, 0xC6, 0x7C, 0x00],
        '9' => [0x7C, 0xC6, 0xC6, 0x7E, 0x06, 0x0C, 0x78, 0x00],
        ':' => [0x00, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00],
        '[' => [0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0x00],
        ']' => [0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFE, 0x00],
        '|' => [0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        '?' => [0x7C, 0xC6, 0x06, 0x1C, 0x18, 0x00, 0x18, 0x00],
        'A' | 'a' => [0x38, 0x6C, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0x00],
        'B' | 'b' => [0xFC, 0xC6, 0xC6, 0xFC, 0xC6, 0xC6, 0xFC, 0x00],
        'C' | 'c' => [0x7C, 0xC6, 0xC0, 0xC0, 0xC0, 0xC6, 0x7C, 0x00],
        'D' | 'd' => [0xF8, 0xCC, 0xC6, 0xC6, 0xC6, 0xCC, 0xF8, 0x00],
        'E' | 'e' => [0xFE, 0xC0, 0xC0, 0xF8, 0xC0, 0xC0, 0xFE, 0x00],
        'F' | 'f' => [0xFE, 0xC0, 0xC0, 0xF8, 0xC0, 0xC0, 0xC0, 0x00],
        'G' | 'g' => [0x7C, 0xC6, 0xC0, 0xCE, 0xC6, 0xC6, 0x7E, 0x00],
        'H' | 'h' => [0xC6, 0xC6, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0x00],
        'I' | 'i' => [0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00],
        'J' | 'j' => [0x1E, 0x06, 0x06, 0x06, 0xC6, 0xC6, 0x7C, 0x00],
        'K' | 'k' => [0xC6, 0xCC, 0xD8, 0xF0, 0xD8, 0xCC, 0xC6, 0x00],
        'L' | 'l' => [0xC0, 0xC0, 0xC0, 0xC0, 0xC0, 0xC0, 0xFE, 0x00],
        'M' | 'm' => [0xC6, 0xEE, 0xFE, 0xD6, 0xC6, 0xC6, 0xC6, 0x00],
        'N' | 'n' => [0xC6, 0xE6, 0xF6, 0xDE, 0xCE, 0xC6, 0xC6, 0x00],
        'O' | 'o' => [0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
        'P' | 'p' => [0xFC, 0xC6, 0xC6, 0xFC, 0xC0, 0xC0, 0xC0, 0x00],
        'Q' | 'q' => [0x7C, 0xC6, 0xC6, 0xC6, 0xD6, 0xDE, 0x7C, 0x06],
        'R' | 'r' => [0xFC, 0xC6, 0xC6, 0xFC, 0xD8, 0xCC, 0xC6, 0x00],
        'S' | 's' => [0x7C, 0xC6, 0xC0, 0x7C, 0x06, 0xC6, 0x7C, 0x00],
        'T' | 't' => [0xFE, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00],
        'U' | 'u' => [0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
        'V' | 'v' => [0xC6, 0xC6, 0xC6, 0xC6, 0x6C, 0x38, 0x10, 0x00],
        'W' | 'w' => [0xC6, 0xC6, 0xC6, 0xD6, 0xFE, 0xEE, 0xC6, 0x00],
        'X' | 'x' => [0xC6, 0x6C, 0x38, 0x38, 0x6C, 0xC6, 0xC6, 0x00],
        'Y' | 'y' => [0xC6, 0xC6, 0x6C, 0x38, 0x18, 0x18, 0x18, 0x00],
        'Z' | 'z' => [0xFE, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0xFE, 0x00],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
