//! Camera formats to RGBA, scaling and JPEG.

use penlight_core::{Device, Error, Result};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Rgb,
    Gray,
    /// Packed 4:2:2, the usual uncompressed webcam format.
    Yuyv,
    /// Brightness plane followed by interleaved colour at half size.
    Nv12,
    /// One JPEG per picture.
    Mjpeg,
}

#[derive(Debug, Clone)]
pub struct Raw {
    pub w: u32,
    pub h: u32,
    pub format: Format,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

fn bad(m: impl ToString) -> Error {
    Error::Hardware(Device::Camera, m.to_string())
}

#[inline]
fn yuv(y: u8, u: u8, v: u8) -> [u8; 4] {
    let (c, d, e) = (298 * (i32::from(y) - 16), i32::from(u) - 128, i32::from(v) - 128);
    let b = |x: i32| ((x + 128) >> 8).clamp(0, 255) as u8;
    [b(c + 409 * e), b(c - 100 * d - 208 * e), b(c + 516 * d), 255]
}

impl Raw {
    /// Converts into `px`, reusing its memory.
    pub fn to_rgba(&self, mut px: Vec<u8>) -> Result<Rgba> {
        let (w, h) = (self.w as usize, self.h as usize);
        let n = w * h;
        let need = match self.format {
            Format::Rgb => n * 3,
            Format::Gray => n,
            Format::Yuyv => n * 2,
            Format::Nv12 => n + w * h.div_ceil(2),
            Format::Mjpeg => 2,
        };
        if n == 0 || self.data.len() < need {
            return Err(bad("incomplete picture"));
        }
        px.clear();
        px.reserve(n * 4);
        match self.format {
            Format::Rgb => {
                for p in self.data[..need].chunks_exact(3) {
                    px.extend_from_slice(&[p[0], p[1], p[2], 255]);
                }
            }
            Format::Gray => {
                for g in &self.data[..need] {
                    px.extend_from_slice(&[*g, *g, *g, 255]);
                }
            }
            Format::Yuyv => {
                for q in self.data[..need].chunks_exact(4) {
                    px.extend_from_slice(&yuv(q[0], q[1], q[3]));
                    px.extend_from_slice(&yuv(q[2], q[1], q[3]));
                }
            }
            Format::Nv12 => {
                let (light, colour) = self.data.split_at(n);
                for (i, y) in light.iter().enumerate() {
                    let c = (i / w / 2) * w + ((i % w) & !1);
                    px.extend_from_slice(&yuv(*y, colour[c], colour[c + 1]));
                }
            }
            Format::Mjpeg => return unpack(&self.data, px),
        }
        Ok(Rgba { w: self.w, h: self.h, px })
    }
}

/// One plane of a picture as a phone's camera delivers it.
#[derive(Clone, Copy)]
pub struct Plane<'a> {
    pub data: &'a [u8],
    /// Bytes from one row to the next. Rows may end in padding.
    pub stride: usize,
    /// Bytes from one sample to the next. Two when both colours share a plane.
    pub step: usize,
}

/// Packs a phone's 4:2:0 picture (brightness and two half size colour planes) as [`Format::Nv12`]
/// and turns it clockwise by `turn` degrees. `full` says that brightness uses all 256 values.
pub fn upright(w: u32, h: u32, [y, u, v]: [Plane; 3], turn: u32, full: bool) -> Result<Raw> {
    // Colour covers two by two pixels, so an odd last row or column is left out.
    let (w, h) = ((w & !1) as usize, (h & !1) as usize);
    let fits = |p: Plane, w: usize, h: usize| p.data.len() > (h - 1) * p.stride + (w - 1) * p.step;
    if w == 0 || h == 0 || !fits(y, w, h) || !fits(u, w / 2, h / 2) || !fits(v, w / 2, h / 2) {
        return Err(bad("incomplete picture"));
    }
    let squeeze = |low: f32, span: f32| -> [u8; 256] {
        std::array::from_fn(|i| if full { (low + i as f32 * span / 255.0).round() as u8 } else { i as u8 })
    };
    let (light, colour) = (squeeze(16.0, 219.0), squeeze(16.0, 224.0));

    // For each plane: where the first sample of the turned picture is, and the way to the next
    // sample and to the next row.
    let path = |p: Plane, w: usize, h: usize| {
        let (step, stride) = (p.step as isize, p.stride as isize);
        let (right, down) = ((w as isize - 1) * step, (h as isize - 1) * stride);
        match turn % 360 {
            90 => (down, -stride, step),
            180 => (down + right, -step, -stride),
            270 => (right, stride, -step),
            _ => (0, step, stride),
        }
    };
    let (nw, nh) = if turn % 180 == 90 { (h, w) } else { (w, h) };
    let mut data = Vec::with_capacity(nw * nh * 3 / 2);
    let (start, step, row) = path(y, w, h);
    for r in 0..nh as isize {
        let at = start + r * row;
        data.extend((0..nw as isize).map(|c| light[usize::from(y.data[(at + c * step) as usize])]));
    }
    let ((us, ustep, urow), (vs, vstep, vrow)) = (path(u, w / 2, h / 2), path(v, w / 2, h / 2));
    for r in 0..nh as isize / 2 {
        for c in 0..nw as isize / 2 {
            data.push(colour[usize::from(u.data[(us + r * urow + c * ustep) as usize])]);
            data.push(colour[usize::from(v.data[(vs + r * vrow + c * vstep) as usize])]);
        }
    }
    Ok(Raw { w: nw as u32, h: nh as u32, format: Format::Nv12, data })
}

/// The size to ask a phone's camera for: 720p, or the closest it has.
pub fn best_size(offers: &[(i32, i32)]) -> Option<(i32, i32)> {
    offers.iter().copied().min_by_key(|(w, h)| (w - 1280).abs() + (h - 720).abs())
}

/// Decodes a JPEG into `px`, reusing its memory.
pub fn unpack(jpeg: &[u8], mut px: Vec<u8>) -> Result<Rgba> {
    let mut d = jpeg_decoder::Decoder::new(jpeg);
    let data = d.decode().map_err(bad)?;
    let info = d.info().ok_or_else(|| bad("no header"))?;
    px.clear();
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            for p in data.chunks_exact(3) {
                px.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        jpeg_decoder::PixelFormat::L8 => {
            for g in &data {
                px.extend_from_slice(&[*g, *g, *g, 255]);
            }
        }
        f => return Err(bad(format!("{f:?}"))),
    }
    Ok(Rgba { w: info.width.into(), h: info.height.into(), px })
}

impl Rgba {
    pub fn aspect(&self) -> f32 {
        self.w as f32 / self.h.max(1) as f32
    }

    /// Shrinks by averaging so the longest side is at most `edge`. Never enlarges.
    pub fn within(&self, edge: u32) -> Cow<'_, Rgba> {
        let longest = self.w.max(self.h);
        if longest <= edge {
            return Cow::Borrowed(self);
        }
        let scaled = |s: u32| ((s as f32 * edge as f32 / longest as f32).round() as u32).max(1);
        let (nw, nh) = (scaled(self.w), scaled(self.h));
        let (w, h) = (self.w as usize, self.h as usize);
        let span = |i: usize, n: usize, of: usize| (i * of / n, ((i + 1) * of / n).max(i * of / n + 1));
        let mut px = Vec::with_capacity((nw * nh * 4) as usize);
        for y in 0..nh as usize {
            let (y0, y1) = span(y, nh as usize, h);
            for x in 0..nw as usize {
                let (x0, x1) = span(x, nw as usize, w);
                let mut sum = [0u32; 3];
                for row in y0..y1 {
                    for p in self.px[(row * w + x0) * 4..(row * w + x1) * 4].chunks_exact(4) {
                        sum.iter_mut().zip(p).for_each(|(s, v)| *s += u32::from(*v));
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                px.extend_from_slice(&[(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
            }
        }
        Cow::Owned(Rgba { w: nw, h: nh, px })
    }

    pub fn jpeg(&self, quality: u8) -> Result<Vec<u8>> {
        let side = |s: u32| u16::try_from(s).map_err(bad);
        let mut out = Vec::with_capacity(self.px.len() / 12);
        jpeg_encoder::Encoder::new(&mut out, quality)
            .encode(&self.px, side(self.w)?, side(self.h)?, jpeg_encoder::ColorType::Rgba)
            .map_err(bad)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(w: u32, h: u32, format: Format, data: Vec<u8>) -> Raw {
        Raw { w, h, format, data }
    }
    fn near(px: &[u8], want: [i32; 3], by: i32) {
        for (p, w) in px.iter().zip(want) {
            assert!((i32::from(*p) - w).abs() <= by, "{px:?} vs {want:?}");
        }
    }

    #[test]
    fn webcam_formats() {
        let grey = raw(2, 1, Format::Yuyv, vec![126, 128, 126, 128]).to_rgba(vec![]).unwrap();
        near(&grey.px, [128, 128, 128], 2);
        let red = raw(2, 1, Format::Yuyv, vec![81, 90, 81, 240]).to_rgba(vec![]).unwrap();
        near(&red.px[4..], [255, 0, 0], 12);
        let nv = raw(2, 2, Format::Nv12, vec![16, 235, 16, 235, 128, 128]).to_rgba(vec![]).unwrap();
        near(&nv.px, [0, 0, 0], 1);
        near(&nv.px[4..], [255, 255, 255], 1);
        let rgb = raw(1, 1, Format::Rgb, vec![1, 2, 3]).to_rgba(vec![9; 64]).unwrap();
        assert_eq!(rgb.px, [1, 2, 3, 255]);
    }

    /// Four pixels wide and two high, with two bytes of padding after each row, as phones have it.
    fn phone(turn: u32, full: bool) -> Raw {
        let y = [10, 20, 30, 40, 0, 0, 50, 60, 70, 80];
        let uv = [1, 2, 3, 4];
        let planes = [
            Plane { data: &y, stride: 6, step: 1 },
            Plane { data: &uv, stride: 6, step: 2 },
            Plane { data: &uv[1..], stride: 6, step: 2 },
        ];
        upright(4, 2, planes, turn, full).unwrap()
    }

    #[test]
    fn phone_pictures_are_packed_and_turned() {
        let r = phone(0, false);
        assert_eq!((r.w, r.h, r.format), (4, 2, Format::Nv12));
        assert_eq!(r.data, [10, 20, 30, 40, 50, 60, 70, 80, 1, 2, 3, 4]);
        // Clockwise: the bottom left corner becomes the top left one.
        let r = phone(90, false);
        assert_eq!((r.w, r.h), (2, 4));
        assert_eq!(r.data, [50, 10, 60, 20, 70, 30, 80, 40, 1, 2, 3, 4]);
        let r = phone(180, false);
        assert_eq!(r.data, [80, 70, 60, 50, 40, 30, 20, 10, 3, 4, 1, 2]);
        let r = phone(270, false);
        assert_eq!((r.w, r.h), (2, 4));
        assert_eq!(r.data, [40, 80, 30, 70, 20, 60, 10, 50, 3, 4, 1, 2]);
        assert!(r.to_rgba(vec![]).is_ok());
    }

    #[test]
    fn phone_pictures_keep_black_white_and_grey() {
        let (black_and_white, grey) = ([0, 255, 0, 255], [128]);
        let planes = [
            Plane { data: &black_and_white, stride: 2, step: 1 },
            Plane { data: &grey, stride: 1, step: 1 },
            Plane { data: &grey, stride: 1, step: 1 },
        ];
        let img = upright(2, 2, planes, 0, true).unwrap().to_rgba(vec![]).unwrap();
        near(&img.px, [0, 0, 0], 1);
        near(&img.px[4..], [255, 255, 255], 1);
        assert!(upright(4, 2, planes, 0, true).is_err(), "planes smaller than promised");
        assert!(upright(1, 1, planes, 0, true).is_err());
    }

    #[test]
    fn phones_are_asked_for_720p() {
        assert_eq!(best_size(&[(4000, 3000), (1280, 720), (640, 480)]), Some((1280, 720)));
        assert_eq!(best_size(&[(4000, 3000), (1280, 960), (640, 480)]), Some((1280, 960)));
        assert_eq!(best_size(&[]), None);
    }

    #[test]
    fn broken_pictures_are_errors() {
        assert!(raw(640, 480, Format::Yuyv, vec![0; 9]).to_rgba(vec![]).is_err());
        assert!(raw(0, 0, Format::Rgb, vec![]).to_rgba(vec![]).is_err());
        assert!(raw(2, 2, Format::Mjpeg, vec![1, 2, 3, 4]).to_rgba(vec![]).is_err());
    }

    #[test]
    fn scales_and_survives_jpeg() {
        let px = (0..1280 * 720).flat_map(|_| [200u8, 40, 30, 255]).collect();
        let img = Rgba { w: 1280, h: 720, px };
        let small = img.within(768);
        assert_eq!((small.w, small.h), (768, 432));
        assert!(matches!(small.within(768), Cow::Borrowed(_)));
        let jpeg = small.jpeg(72).unwrap();
        assert!(jpeg.len() < 20_000);
        let back = unpack(&jpeg, vec![]).unwrap();
        assert_eq!((back.w, back.h), (768, 432));
        near(&back.px, [200, 40, 30], 8);
    }
}
