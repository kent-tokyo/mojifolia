use rten_tensor::NdTensor;

use crate::models::ChannelOrder;
use crate::Quad;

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
        let x = (x - 0.5).clamp(0.0, (self.width - 1) as f64);
        let y = (y - 0.5).clamp(0.0, (self.height - 1) as f64);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let px = |x: usize, y: usize, c: usize| f32::from(self.data[(y * self.width + x) * 3 + c]);
        std::array::from_fn(|c| {
            let top = px(x0, y0, c) * (1.0 - fx) + px(x1, y0, c) * fx;
            let bottom = px(x0, y1, c) * (1.0 - fx) + px(x1, y1, c) * fx;
            top * (1.0 - fy) + bottom * fy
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
        let mut out = NdTensor::zeros([1, 3, height, padded_width]);
        for y in 0..height {
            for x in 0..width {
                let p = quad.at(
                    (x as f64 + 0.5) / width as f64,
                    (y as f64 + 0.5) / height as f64,
                );
                let mut rgb = self.sample(p.x, p.y);
                if matches!(order, ChannelOrder::Bgr) {
                    rgb.reverse();
                }
                for c in 0..3 {
                    out[[0, c, y, x]] = (rgb[c] / 255.0 - mean[c]) / std[c];
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::RgbImage;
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
