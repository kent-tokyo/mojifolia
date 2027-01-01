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
