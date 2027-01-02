use rayon::prelude::*;
use rten_tensor::NdTensor;

use crate::models::ChannelOrder;
use crate::Quad;

/// Smallest output for which an upright crop precomputes its positions.
const LARGE_CROP: usize = 250_000;

/// The two pixels around a position on one axis and the weight of the second.
#[derive(Clone, Copy)]
struct Axis {
    low: usize,
    high: usize,
    part: f32,
}

impl Axis {
    fn new(position: f64, size: usize) -> Self {
        let p = (position - 0.5).clamp(0.0, (size - 1) as f64);
        let low = p as usize;
        Self {
            low,
            high: (low + 1).min(size - 1),
            part: (p - low as f64) as f32,
        }
    }
}

/// Borrowed 8-bit RGB pixels, row major.
#[derive(Clone, Copy)]
pub(crate) struct RgbImage<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
}

impl RgbImage<'_> {
    /// Bilinear sample at pixel-center coordinates, clamped to the image.
    fn sample(&self, x: f64, y: f64) -> [f32; 3] {
        self.blend(Axis::new(x, self.width), Axis::new(y, self.height))
    }

    #[inline]
    fn blend(&self, x: Axis, y: Axis) -> [f32; 3] {
        let px = |x: usize, y: usize, c: usize| f32::from(self.data[(y * self.width + x) * 3 + c]);
        std::array::from_fn(|c| {
            let top = px(x.low, y.low, c) * (1.0 - x.part) + px(x.high, y.low, c) * x.part;
            let bottom = px(x.low, y.high, c) * (1.0 - x.part) + px(x.high, y.high, c) * x.part;
            top * (1.0 - y.part) + bottom * y.part
        })
    }

    /// The ink inside the bounds of `quad` is one flat stroke: a dash. Ink
    /// that reaches the edge of the box (a ruling line, a neighbour) is
    /// ignored.
    pub fn is_flat_stroke(&self, quad: &Quad) -> bool {
        let (l, t, r, b) = quad.bounds();
        // A box can end right at the tips of a dash: look a little past it.
        let pad = (b - t) / 2.0;
        let (l, r) = (l - pad, r + pad);
        let x0 = (l.max(0.0) as usize).min(self.width);
        let y0 = (t.max(0.0) as usize).min(self.height);
        let w = (r.max(0.0).ceil() as usize)
            .min(self.width)
            .saturating_sub(x0);
        let h = (b.max(0.0).ceil() as usize)
            .min(self.height)
            .saturating_sub(y0);
        let mut dark: Vec<bool> = (0..w * h)
            .map(|i| {
                let p = ((y0 + i / w) * self.width + x0 + i % w) * 3;
                self.data[p..p + 3]
                    .iter()
                    .map(|&v| u32::from(v))
                    .sum::<u32>()
                    < 3 * 160
            })
            .collect();
        // Bounds of the ink that stays clear of the edges.
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        let mut ink = 0;
        for seed in 0..w * h {
            if !dark[seed] {
                continue;
            }
            dark[seed] = false;
            let mut stack = vec![seed];
            let mut part = Vec::new();
            let mut edge = false;
            while let Some(i) = stack.pop() {
                let (x, y) = (i % w, i / w);
                edge |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
                part.push((x, y));
                for (nx, ny) in [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ] {
                    if nx < w && ny < h && dark[ny * w + nx] {
                        dark[ny * w + nx] = false;
                        stack.push(ny * w + nx);
                    }
                }
            }
            if edge {
                continue;
            }
            for (x, y) in part {
                ink += 1;
                (left, right) = (left.min(x), right.max(x + 1));
                (top, bottom) = (top.min(y), bottom.max(y + 1));
            }
        }
        if ink == 0 {
            return false;
        }
        let (width, height) = (right - left, bottom - top);
        width >= 3 * height && height * 3 <= h && ink * 3 >= width * height * 2
    }

    /// Resample `quad` to `width` x `height` into a normalized NCHW tensor of
    /// width `padded_width`. Padding stays zero.
    #[allow(clippy::too_many_arguments)]
    pub fn crop(
        &self,
        quad: &Quad,
        width: usize,
        height: usize,
        padded_width: usize,
        order: ChannelOrder,
        mean: [f32; 3],
        std: [f32; 3],
    ) -> NdTensor<f32, 4> {
        let u = |x: usize| (x as f64 + 0.5) / width as f64;
        let v = |y: usize| (y as f64 + 0.5) / height as f64;
        let [tl, tr, br, bl] = quad.0;
        let upright = tl.y == tr.y && bl.y == br.y && tl.x == bl.x && tr.x == br.x;
        // An upright rectangle has one x per column and one y per row, so a
        // whole page works out its columns once. They are allocated before the
        // output to keep the heap from fragmenting.
        let columns: Vec<Axis> = if upright && width * height >= LARGE_CROP {
            (0..width)
                .map(|x| Axis::new(quad.at(u(x), 0.0).x, self.width))
                .collect()
        } else {
            Vec::new()
        };
        let mut out = NdTensor::zeros([1, 3, height, padded_width]);
        let normal = |c: usize, mut rgb: [f32; 3]| {
            if matches!(order, ChannelOrder::Bgr) {
                rgb.reverse();
            }
            (rgb[c] / 255.0 - mean[c]) / std[c]
        };
        let pixel = |x: usize, y: usize, row: Option<Axis>| match row {
            Some(row) => self.blend(columns[x], row),
            None => {
                let p = quad.at(u(x), v(y));
                self.sample(p.x, p.y)
            }
        };
        let row_of =
            |y: usize| (!columns.is_empty()).then(|| Axis::new(quad.at(0.0, v(y)).y, self.height));
        if width * height >= LARGE_CROP {
            // A page: one task for each row of each channel.
            if let Some(data) = out.data_mut() {
                rten::thread_pool().run(|| {
                    data.par_chunks_mut(padded_width)
                        .enumerate()
                        .for_each(|(i, line)| {
                            let (c, y) = (i / height, i % height);
                            let row = row_of(y);
                            for (x, value) in line[..width].iter_mut().enumerate() {
                                *value = normal(c, pixel(x, y, row));
                            }
                        });
                });
            }
        } else {
            for y in 0..height {
                let row = row_of(y);
                for x in 0..width {
                    let rgb = pixel(x, y, row);
                    for c in 0..3 {
                        out[[0, c, y, x]] = normal(c, rgb);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::RgbImage;
    use crate::models::ChannelOrder;
    use crate::Quad;

    /// A white 60x40 image with black rectangles (x, y, width, height).
    fn flat(marks: &[(usize, usize, usize, usize)]) -> bool {
        let mut data = vec![255; 60 * 40 * 3];
        for &(x, y, w, h) in marks {
            for row in y..y + h {
                data[(row * 60 + x) * 3..(row * 60 + x + w) * 3].fill(0);
            }
        }
        let image = RgbImage {
            data: &data,
            width: 60,
            height: 40,
        };
        image.is_flat_stroke(&Quad::from_rect(5.0, 5.0, 50.0, 30.0))
    }

    /// The shortcut for a whole page must give the same pixels as sampling
    /// every position on its own.
    #[test]
    fn a_large_upright_crop_matches_point_sampling() {
        let data: Vec<u8> = (0..97 * 61 * 3).map(|i| (i * 31 % 251) as u8).collect();
        let image = RgbImage {
            data: &data,
            width: 97,
            height: 61,
        };
        let quad = Quad::from_rect(0.0, 0.0, 97.0, 61.0);
        let (width, height) = (640, 416);
        let (mean, std) = ([0.4, 0.5, 0.6], [0.2, 0.3, 0.4]);
        let out = image.crop(&quad, width, height, width, ChannelOrder::Bgr, mean, std);
        for y in 0..height {
            for x in 0..width {
                let p = quad.at(
                    (x as f64 + 0.5) / width as f64,
                    (y as f64 + 0.5) / height as f64,
                );
                let mut rgb = image.sample(p.x, p.y);
                rgb.reverse();
                for c in 0..3 {
                    assert_eq!(out[[0, c, y, x]], (rgb[c] / 255.0 - mean[c]) / std[c]);
                }
            }
        }
    }

    #[test]
    fn a_dash_is_a_flat_stroke() {
        assert!(flat(&[(18, 19, 24, 3)]));
        // A box that ends at the tips of the dash.
        assert!(flat(&[(4, 19, 52, 3)]));
        // A ruling line through the box does not count.
        assert!(flat(&[(18, 19, 24, 3), (0, 6, 60, 1), (0, 5, 60, 1)]));
        // "1", "I", "=", nothing.
        assert!(!flat(&[(28, 10, 4, 20)]));
        assert!(!flat(&[(22, 10, 16, 3), (28, 10, 4, 20), (22, 28, 16, 3)]));
        assert!(!flat(&[(18, 14, 24, 3), (18, 24, 24, 3)]));
        assert!(!flat(&[]));
    }
}
