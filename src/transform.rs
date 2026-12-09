use fast_image_resize as fr;
use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::loader::DecodedImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Rotation {
    pub fn cw(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg90,
            Self::Deg90 => Self::Deg180,
            Self::Deg180 => Self::Deg270,
            Self::Deg270 => Self::Deg0,
        }
    }

    pub fn ccw(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg270,
            Self::Deg90 => Self::Deg0,
            Self::Deg180 => Self::Deg90,
            Self::Deg270 => Self::Deg180,
        }
    }
}

pub struct ViewTransform {
    pub fit_mode: bool,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub rotation: Rotation,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self {
            fit_mode: true,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            rotation: Rotation::Deg0,
        }
    }
}

impl ViewTransform {
    pub fn reset_fit(&mut self) {
        self.fit_mode = true;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    pub fn set_one_to_one(&mut self) {
        self.fit_mode = false;
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    pub fn effective_zoom(&self, img_w: u32, img_h: u32, win_w: u32, win_h: u32) -> f32 {
        if self.fit_mode {
            let (rw, rh) = rotated_dims(img_w, img_h, self.rotation);
            if rw == 0 || rh == 0 || win_w == 0 || win_h == 0 {
                return 1.0;
            }
            let sx = win_w as f32 / rw as f32;
            let sy = win_h as f32 / rh as f32;
            sx.min(sy)
        } else {
            self.zoom
        }
    }
}

pub fn rotated_dims(w: u32, h: u32, rot: Rotation) -> (u32, u32) {
    match rot {
        Rotation::Deg0 | Rotation::Deg180 => (w, h),
        Rotation::Deg90 | Rotation::Deg270 => (h, w),
    }
}

/// Render `img` into `dst_buf` (`0x00RRGGBB` u32) of size `win_w x win_h` using SIMD resizing.
pub fn render_image(
    img: &DecodedImage,
    transform: &ViewTransform,
    win_w: u32,
    win_h: u32,
    dst_buf: &mut [u32],
    resizer: &mut Resizer,
) {
    let bg_color: u32 = 0x00141414;
    dst_buf.fill(bg_color);

    if win_w == 0 || win_h == 0 || img.width == 0 || img.height == 0 {
        return;
    }

    let (rot_w, rot_h, rot_rgba): (u32, u32, std::borrow::Cow<'_, [u8]>) = match transform.rotation {
        Rotation::Deg0 => (img.width, img.height, std::borrow::Cow::Borrowed(&img.rgba)),
        rot => {
            let (rw, rh) = rotated_dims(img.width, img.height, rot);
            let rotated = rotate_rgba(&img.rgba, img.width, img.height, rot);
            (rw, rh, std::borrow::Cow::Owned(rotated))
        }
    };

    let scale = transform.effective_zoom(img.width, img.height, win_w, win_h);
    let disp_w = (rot_w as f32 * scale).round().max(1.0) as i32;
    let disp_h = (rot_h as f32 * scale).round().max(1.0) as i32;

    let center_x = win_w as f32 / 2.0 + transform.pan_x;
    let center_y = win_h as f32 / 2.0 + transform.pan_y;

    let dst_x0 = (center_x - disp_w as f32 / 2.0).round() as i32;
    let dst_y0 = (center_y - disp_h as f32 / 2.0).round() as i32;
    let dst_x1 = dst_x0 + disp_w;
    let dst_y1 = dst_y0 + disp_h;

    // Intersect destination rect with window bounds
    let vis_x0 = dst_x0.max(0);
    let vis_y0 = dst_y0.max(0);
    let vis_x1 = dst_x1.min(win_w as i32);
    let vis_y1 = dst_y1.min(win_h as i32);

    if vis_x0 >= vis_x1 || vis_y0 >= vis_y1 {
        return;
    }

    let vis_w = (vis_x1 - vis_x0) as u32;
    let vis_h = (vis_y1 - vis_y0) as u32;

    // Map visible destination rect back to source image coordinates (Viewport-First Cropping)
    let src_x = ((vis_x0 - dst_x0) as f32 / scale).max(0.0);
    let src_y = ((vis_y0 - dst_y0) as f32 / scale).max(0.0);
    let src_w = (vis_w as f32 / scale).min(rot_w as f32 - src_x).max(1.0);
    let src_h = (vis_h as f32 / scale).min(rot_h as f32 - src_y).max(1.0);

    let Ok(src_image) = ImageRef::new(rot_w, rot_h, &rot_rgba, PixelType::U8x4) else {
        return;
    };

    let mut dst_image = Image::new(vis_w, vis_h, PixelType::U8x4);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(fr::FilterType::Bilinear))
        .crop(src_x as f64, src_y as f64, src_w as f64, src_h as f64);

    if resizer.resize(&src_image, &mut dst_image, Some(&options)).is_err() {
        return;
    }

    let resized_bytes = dst_image.buffer();
    let vw = vis_w as usize;
    let ww = win_w as usize;

    for row in 0..vis_h as usize {
        let dst_row_start = (vis_y0 as usize + row) * ww + vis_x0 as usize;
        let src_row_start = row * vw * 4;
        for col in 0..vw {
            let si = src_row_start + col * 4;
            let r = resized_bytes[si] as u32;
            let g = resized_bytes[si + 1] as u32;
            let b = resized_bytes[si + 2] as u32;
            dst_buf[dst_row_start + col] = (r << 16) | (g << 8) | b;
        }
    }
}

fn rotate_rgba(src: &[u8], w: u32, h: u32, rot: Rotation) -> Vec<u8> {
    let w = w as usize;
    let h = h as usize;
    let mut dst = vec![0u8; src.len()];

    match rot {
        Rotation::Deg0 => dst.copy_from_slice(src),
        Rotation::Deg90 => {
            for y in 0..h {
                for x in 0..w {
                    let si = (y * w + x) * 4;
                    let nx = h - 1 - y;
                    let ny = x;
                    let di = (ny * h + nx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
        Rotation::Deg180 => {
            for y in 0..h {
                for x in 0..w {
                    let si = (y * w + x) * 4;
                    let nx = w - 1 - x;
                    let ny = h - 1 - y;
                    let di = (ny * w + nx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
        Rotation::Deg270 => {
            for y in 0..h {
                for x in 0..w {
                    let si = (y * w + x) * 4;
                    let nx = y;
                    let ny = w - 1 - x;
                    let di = (ny * h + nx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
    }

    dst
}
