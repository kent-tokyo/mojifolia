//! DB text detection: one box per text line.

use rayon::prelude::*;
use rten_imageproc::{find_contours, min_area_rect, simplify_polygon, RetrievalMode};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

use super::{load, run, RgbImage};
use crate::models::{DetectionSpec, Files};
use crate::{Error, Point, Quad, Transform};

/// Input sides must be a multiple of the network stride.
const STRIDE: usize = 32;
const MIN_BOX_SIDE: f64 = 3.0;

pub(crate) struct Detector {
    model: rten::Model,
    spec: DetectionSpec,
}

pub(crate) struct Detection {
    pub quads: Vec<Quad>,
    /// Maps original image coordinates to detector input coordinates.
    pub resize: Transform,
}

impl Detector {
    pub fn load(spec: DetectionSpec, files: &mut Files) -> Result<Self, Error> {
        let model = load(spec.model_bytes(files)?)?;
        Ok(Self { model, spec })
    }

    pub fn spec(&self) -> &DetectionSpec {
        &self.spec
    }

    pub fn detect(&self, image: RgbImage, max_boxes: usize) -> Result<Detection, Error> {
        let spec = &self.spec;
        let scale = (spec.max_side as f64 / image.width.max(image.height) as f64).min(1.0);
        let round =
            |v: usize| ((v as f64 * scale / STRIDE as f64).round() as usize * STRIDE).max(STRIDE);
        let (width, height) = (round(image.width), round(image.height));
        let full = Quad::from_rect(0.0, 0.0, image.width as f64, image.height as f64);
        let input = image.crop(
            &full,
            width,
            height,
            width,
            spec.channel_order,
            spec.mean,
            spec.std,
        );

        let output = run(&self.model, input)?;
        if output.shape() != [1, 1, height, width] {
            return Err(Error::UnsupportedModel(
                "detector output is not [1, 1, height, width]".into(),
            ));
        }
        let probs: NdTensor<f32, 2> = output
            .into_shape([height, width].as_slice())
            .try_into()
            .map_err(|_| Error::Inference("cannot reshape detector output".into()))?;

        let resize = Transform::scale(
            width as f64 / image.width as f64,
            height as f64 / image.height as f64,
        );
        let back = resize
            .inverse()
            .ok_or_else(|| Error::Inference("empty detector input".into()))?;
        let quads = boxes(probs.view(), spec)
            .into_iter()
            .map(|q| back.apply_quad(q))
            .collect::<Vec<_>>();
        if quads.len() > max_boxes {
            return Err(Error::LimitExceeded {
                what: "detected line count",
                limit: max_boxes as u64,
                actual: quads.len() as u64,
            });
        }
        Ok(Detection { quads, resize })
    }
}

/// Boxes of the connected regions of `probs`, grown back by the DB unclip
/// distance `area * ratio / perimeter`.
fn boxes(probs: NdTensorView<f32, 2>, spec: &DetectionSpec) -> Vec<Quad> {
    let mask = probs.map(|p| *p > spec.threshold);
    let contours: Vec<_> = find_contours(mask.view(), RetrievalMode::External)
        .iter()
        .map(|poly| poly.iter().map(|p| p.to_f32()).collect::<Vec<_>>())
        .collect();
    rten::thread_pool().run(|| {
        contours
            .par_iter()
            .filter_map(|points| {
                if mean_inside(probs, points) < spec.box_threshold {
                    return None;
                }
                let mut rect = min_area_rect(&simplify_polygon(points, 1.0))?;
                let (w, h) = (rect.width(), rect.height());
                if f64::from(w.min(h)) < MIN_BOX_SIDE {
                    return None;
                }
                let grow = w * h * spec.unclip_ratio / (2.0 * (w + h));
                rect.resize(w + 2.0 * grow, h + 2.0 * grow);
                Some(upright(rect.corners().map(|p| Point {
                    x: f64::from(p.x),
                    y: f64::from(p.y),
                })))
            })
            .collect()
    })
}

/// Mean probability over the pixels inside the polygon (even-odd rule).
fn mean_inside(probs: NdTensorView<f32, 2>, poly: &[rten_imageproc::PointF]) -> f32 {
    let [height, width] = probs.shape();
    let top = poly.iter().map(|p| p.y).fold(f32::MAX, f32::min).max(0.0) as usize;
    let bottom = poly.iter().map(|p| p.y).fold(0.0, f32::max) as usize;
    let (mut sum, mut count) = (0.0, 0usize);
    let mut crossings = Vec::new();
    for y in top..=bottom.min(height.saturating_sub(1)) {
        crossings.clear();
        let yf = y as f32;
        for (i, a) in poly.iter().enumerate() {
            let b = poly[(i + 1) % poly.len()];
            if (a.y <= yf) != (b.y <= yf) {
                crossings.push(a.x + (yf - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
        crossings.sort_by(f32::total_cmp);
        for span in crossings.as_chunks::<2>().0 {
            let start = span[0].max(0.0) as usize;
            for x in start..=(span[1] as usize).min(width.saturating_sub(1)) {
                sum += probs[[y, x]];
                count += 1;
            }
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f32
    }
}

/// Order corners as top left, top right, bottom right, bottom left. Assumes
/// the box is tilted by less than 45 degrees.
fn upright(mut c: [Point; 4]) -> Quad {
    c.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let [mut l0, mut l1, mut r0, mut r1] = c;
    if l0.y > l1.y {
        std::mem::swap(&mut l0, &mut l1);
    }
    if r0.y > r1.y {
        std::mem::swap(&mut r0, &mut r1);
    }
    Quad([l0, r0, r1, l1])
}

#[cfg(test)]
mod tests {
    use super::upright;
    use crate::{Point, Quad};

    #[test]
    fn corners_are_ordered_clockwise_from_top_left() {
        let q = Quad::from_rect(1.0, 2.0, 30.0, 10.0);
        let p: [Point; 4] = q.0;
        assert_eq!(upright([p[2], p[0], p[3], p[1]]), q);
    }
}
