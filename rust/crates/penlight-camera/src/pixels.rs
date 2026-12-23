//! Webcam formats to RGBA, scaling and JPEG.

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
