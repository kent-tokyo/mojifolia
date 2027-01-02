//! DB text detection: one box per text line.

use std::sync::OnceLock;

use rayon::prelude::*;
use rten_imageproc::{find_contours, min_area_rect, simplify_polygon, RetrievalMode};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

use super::{load_wide, run, stacked, RgbImage};
use crate::models::{DetectionSpec, Files};
use crate::{Error, Point, Quad, Transform};

/// Input sides must be a multiple of the network stride.
const STRIDE: usize = 32;
const MIN_BOX_SIDE: f64 = 3.0;
/// A page with small text is enlarged by at most this factor, and not at all
/// if the factor would be close to one.
const MAX_ENLARGE: f64 = 2.0;
const MIN_ENLARGE: f64 = 1.25;
/// Rows of the detector input that neighboring bands share on each side of a
/// cut. Text lines up to this height are read whole.
const BAND_OVERLAP: usize = 96;
/// A box this close to a cut may have been cut off by it.
const CUT_MARGIN: usize = 8;

pub(crate) struct Detector {
    model: super::Net,
    spec: DetectionSpec,
    fine: Option<Fine>,
}

/// The larger detector for pages with small text, loaded on first use.
struct Fine {
    spec: DetectionSpec,
    loaded: OnceLock<Box<Detector>>,
}

pub(crate) struct Detection {
    pub quads: Vec<Quad>,
    /// Mean text probability inside each box, in the order of `quads`.
    pub scores: Vec<f32>,
    /// Maps original image coordinates to detector input coordinates.
    pub resize: Transform,
    /// The page was detected again by the fine detector.
    pub fine: bool,
}

impl Detector {
    pub fn load(spec: DetectionSpec, files: &mut Files) -> Result<Self, Error> {
        let model = load_wide(spec.model_bytes(files)?)?;
        Ok(Self {
            model,
            spec,
            fine: None,
        })
    }

    /// Detect pages that had to be shrunk and have small text with `spec`
    /// instead. It is loaded here from memory, or else on first use.
    pub fn with_fine(mut self, spec: DetectionSpec, files: &mut Files) -> Result<Self, Error> {
        let loaded = OnceLock::new();
        if matches!(files, Files::Memory(_)) {
            let _ = loaded.set(Box::new(Self::load(spec.clone(), files)?));
        }
        self.fine = Some(Fine { spec, loaded });
        Ok(self)
    }

    pub fn fine_spec(&self) -> Option<&DetectionSpec> {
        self.fine.as_ref().map(|f| &f.spec)
    }

    fn fine_detector(fine: &Fine) -> Result<&Detector, Error> {
        if let Some(d) = fine.loaded.get() {
            return Ok(d);
        }
        let d = Self::load(fine.spec.clone(), &mut Files::Disk)?;
        Ok(fine.loaded.get_or_init(|| Box::new(d)))
    }

    pub fn spec(&self) -> &DetectionSpec {
        &self.spec
    }

    /// `max_side` replaces the one of the manifest. Only with the one of the
    /// manifest is a page with small text enlarged.
    pub fn detect(
        &self,
        image: RgbImage,
        max_boxes: usize,
        max_side: Option<u32>,
    ) -> Result<Detection, Error> {
        let (mut width, mut height) = self.input_size(image, max_side);
        let mut found = self.find(image, width, height)?;
        if let Some(limit) = self.spec.small_text.filter(|_| max_side.is_none()) {
            let long = image.width.max(image.height) as f64;
            let scale = (self.spec.max_side as f64 / long).min(MAX_ENLARGE);
            let small = median_height(&found).is_some_and(|h| h < f64::from(limit));
            if scale >= MIN_ENLARGE && small {
                (width, height) = rounded(image, scale);
                found = self.find(image, width, height)?;
            }
        }
        let mut used_fine = false;
        if let (Some(fine), Some(limit)) = (&self.fine, self.spec.small_text) {
            let shrunk = width < image.width || height < image.height;
            let small = median_height(&found).is_some_and(|h| h < f64::from(limit));
            if max_side.is_none() && shrunk && small {
                let detector = Self::fine_detector(fine)?;
                (width, height) = detector.input_size(image, None);
                found = detector.find(image, width, height)?;
                used_fine = true;
            }
        }
        let resize = Transform::scale(
            width as f64 / image.width as f64,
            height as f64 / image.height as f64,
        );
        let back = inverse(resize)?;
        let found = found
            .into_iter()
            .map(|(q, score)| (back.apply_quad(q), score))
            .collect();
        let (quads, scores): (Vec<_>, Vec<_>) =
            stacked::split_stacked(image, found).into_iter().unzip();
        if quads.len() > max_boxes {
            return Err(Error::LimitExceeded {
                what: "detected line count",
                limit: max_boxes as u64,
                actual: quads.len() as u64,
            });
        }
        Ok(Detection {
            quads,
            scores,
            resize,
            fine: used_fine,
        })
    }

    /// Size of the detector input for the whole page.
    fn input_size(&self, image: RgbImage, max_side: Option<u32>) -> (usize, usize) {
        let max_side = max_side.map_or(self.spec.max_side, |m| m as usize);
        let scale = (max_side as f64 / image.width.max(image.height) as f64).min(1.0);
        rounded(image, scale)
    }

    fn find(
        &self,
        image: RgbImage,
        width: usize,
        height: usize,
    ) -> Result<Vec<(Quad, f32)>, Error> {
        if let Some(bands) = self.band_list(image, width, height) {
            if let Some(found) = self.detect_bands(image, width, height, &bands)? {
                return Ok(found);
            }
        }
        self.run_band(image, width, height, 0, height)
    }

    /// Maps original image coordinates to detector input coordinates.
    pub fn resize(&self, image: RgbImage, max_side: Option<u32>) -> Transform {
        let (width, height) = self.input_size(image, max_side);
        Transform::scale(
            width as f64 / image.width as f64,
            height as f64 / image.height as f64,
        )
    }

    fn band_list(&self, image: RgbImage, width: usize, height: usize) -> Option<Vec<Band>> {
        let limit = self.spec.band_pixels?;
        (width.saturating_mul(height) > limit).then(|| {
            // Dark pixels of the page rows around one row of the input.
            let ink = |y: usize| {
                let row = y * image.height / height;
                let around = row.saturating_sub(4)..(row + 4).min(image.height);
                around
                    .flat_map(|r| image.data[r * image.width * 3..][..image.width * 3].chunks(3))
                    .filter(|p| p.iter().map(|&v| u32::from(v)).sum::<u32>() < 3 * 160)
                    .count()
            };
            bands(width, height, limit, ink)
        })
    }

    /// Bands in which `image` is detected, for [`Detector::detect_part`]. One
    /// if the page is small enough to be read at once.
    pub fn parts(&self, image: RgbImage) -> usize {
        let (width, height) = self.input_size(image, None);
        self.band_list(image, width, height).map_or(1, |b| b.len())
    }

    /// The boxes of one band, or of the whole page if `part` is `None`, in the
    /// coordinates of `image`. `None` means that the page has to be detected
    /// whole.
    pub fn detect_part(
        &self,
        image: RgbImage,
        part: Option<usize>,
    ) -> Result<Option<Vec<Quad>>, Error> {
        let (width, height) = self.input_size(image, None);
        let found = match (part, self.band_list(image, width, height)) {
            (Some(i), Some(bands)) => {
                let Some(band) = bands.get(i) else {
                    return Err(Error::Inference(format!("no detection part {i}")));
                };
                self.detect_bands(image, width, height, std::slice::from_ref(band))?
            }
            _ => Some(self.run_band(image, width, height, 0, height)?),
        };
        let back = inverse(self.resize(image, None))?;
        Ok(found.map(|f| {
            let quads = f.into_iter().map(|q| (back.apply_quad(q.0), q.1)).collect();
            let split = stacked::split_stacked(image, quads);
            split.into_iter().map(|q| q.0).collect()
        }))
    }

    /// Boxes of the rows `top..bottom` of the page resized to `width` x
    /// `height`, in the coordinates of that resized page. The pixels are the
    /// same as the ones a pass over the whole page sees.
    fn run_band(
        &self,
        image: RgbImage,
        width: usize,
        height: usize,
        top: usize,
        bottom: usize,
    ) -> Result<Vec<(Quad, f32)>, Error> {
        let spec = &self.spec;
        let rows = bottom - top;
        let page_y = |y: usize| y as f64 * image.height as f64 / height as f64;
        let region = Quad::from_rect(
            0.0,
            page_y(top),
            image.width as f64,
            page_y(bottom) - page_y(top),
        );
        let input = image.crop(
            &region,
            width,
            rows,
            width,
            spec.channel_order,
            spec.mean,
            spec.std,
        );
        let output = run(&self.model, input)?;
        if output.shape() != [1, 1, rows, width] {
            return Err(Error::UnsupportedModel(
                "detector output is not [1, 1, height, width]".into(),
            ));
        }
        let probs: NdTensor<f32, 2> = output
            .into_shape([rows, width].as_slice())
            .try_into()
            .map_err(|_| Error::Inference("cannot reshape detector output".into()))?;
        let mut found = boxes(probs.view(), spec);
        for point in found.iter_mut().flat_map(|q| &mut q.0 .0) {
            point.y += top as f64;
        }
        Ok(found)
    }

    /// Detect in overlapping bands. A box belongs to the band whose own rows
    /// hold its center, and is whole there as long as it is no taller than the
    /// overlap. `None` if a taller box reaches a cut, as long vertical lines
    /// do: such a page has to be read in one pass.
    fn detect_bands(
        &self,
        image: RgbImage,
        width: usize,
        height: usize,
        bands: &[Band],
    ) -> Result<Option<Vec<(Quad, f32)>>, Error> {
        if self.spec.stitch_bands && bands.len() > 1 {
            let mut parts = Vec::new();
            for band in bands {
                parts.push(self.run_band(image, width, height, band.top, band.bottom)?);
            }
            return Ok(Some(stitch(parts)));
        }
        let mut found = Vec::new();
        for band in bands {
            for (quad, score) in self.run_band(image, width, height, band.top, band.bottom)? {
                let (_, top, _, bottom) = quad.bounds();
                let cut = (band.top > 0 && top <= (band.top + CUT_MARGIN) as f64)
                    || (band.bottom < height && bottom >= (band.bottom - CUT_MARGIN) as f64);
                if cut && bottom - top > BAND_OVERLAP as f64 {
                    return Ok(None);
                }
                let center = (top + bottom) / 2.0;
                if center >= band.from as f64 && center < band.to as f64 {
                    found.push((quad, score));
                }
            }
        }
        Ok(Some(found))
    }
}

/// A box made of the boxes of one or more bands.
struct Joined {
    bounds: (f64, f64, f64, f64),
    quad: Quad,
    score: f32,
    /// The last band that added to it.
    band: usize,
}

/// Boxes of all bands as one list. Boxes of neighboring bands that cover the
/// same text, whole or in two parts, become one box around both.
fn stitch(parts: Vec<Vec<(Quad, f32)>>) -> Vec<(Quad, f32)> {
    let mut all: Vec<Joined> = Vec::new();
    for (band, boxes) in parts.into_iter().enumerate() {
        for (quad, score) in boxes {
            let (l, t, r, b) = quad.bounds();
            let same = all.iter_mut().find(|j| {
                let (ol, ot, or, ob) = j.bounds;
                let x = or.min(r) - ol.max(l);
                let y = ob.min(b) - ot.max(t);
                j.band + 1 == band
                    && x >= 0.6 * (r - l).min(or - ol)
                    && y >= 0.5 * (b - t).min(ob - ot)
            });
            match same {
                Some(j) => {
                    let (ol, ot, or, ob) = j.bounds;
                    let (l, t, r, b) = (ol.min(l), ot.min(t), or.max(r), ob.max(b));
                    j.bounds = (l, t, r, b);
                    j.quad = Quad::from_rect(l, t, r - l, b - t);
                    j.score = j.score.max(score);
                    j.band = band;
                }
                None => all.push(Joined {
                    bounds: (l, t, r, b),
                    quad,
                    score,
                    band,
                }),
            }
        }
    }
    all.into_iter().map(|j| (j.quad, j.score)).collect()
}

/// The image scaled, with both sides multiples of the network stride.
fn rounded(image: RgbImage, scale: f64) -> (usize, usize) {
    let round =
        |v: usize| ((v as f64 * scale / STRIDE as f64).round() as usize * STRIDE).max(STRIDE);
    (round(image.width), round(image.height))
}

/// Median of the short sides of the boxes: the height of a line of text.
fn median_height(boxes: &[(Quad, f32)]) -> Option<f64> {
    let mut heights: Vec<f64> = boxes
        .iter()
        .map(|(q, _)| q.width().min(q.height()))
        .collect();
    heights.sort_by(f64::total_cmp);
    heights.get(heights.len() / 2).copied()
}

fn inverse(resize: Transform) -> Result<Transform, Error> {
    resize
        .inverse()
        .ok_or_else(|| Error::Inference("empty detector input".into()))
}

/// Rows of the resized page that a band reads (`top..bottom`) and the ones
/// whose boxes it keeps (`from..to`).
struct Band {
    top: usize,
    bottom: usize,
    from: usize,
    to: usize,
}

/// Cut a page of `height` rows into bands of at most about `limit` pixels.
/// `ink` counts the dark pixels of a row; a cut goes through the emptiest row
/// near its place, so that lines and pictures stay whole.
fn bands(width: usize, height: usize, limit: usize, ink: impl Fn(usize) -> usize) -> Vec<Band> {
    // Rows of one band without the overlap on both sides.
    let core = (limit / width).saturating_sub(2 * BAND_OVERLAP) / STRIDE * STRIDE;
    let core = core.max(4 * STRIDE);
    let mut cuts = vec![0];
    let mut from = 0;
    while from + core < height {
        // Cuts stay on the network stride, as the passes over bands should
        // see the same grid as a pass over the whole page.
        let cut = ((from + core / 2) / STRIDE..=(from + core) / STRIDE)
            .rev()
            .map(|i| i * STRIDE)
            .min_by_key(|&y| ink(y))
            .unwrap_or(from + core);
        cuts.push(cut);
        from = cut;
    }
    cuts.push(height);
    let count = cuts.len() - 1;
    cuts.windows(2)
        .enumerate()
        .map(|(i, c)| Band {
            top: c[0].saturating_sub(BAND_OVERLAP),
            bottom: (c[1] + BAND_OVERLAP).min(height),
            from: c[0],
            to: if i + 1 == count { usize::MAX } else { c[1] },
        })
        .collect()
}

/// Boxes of the connected regions of `probs`, grown back by the DB unclip
/// distance `area * ratio / perimeter`.
fn boxes(probs: NdTensorView<f32, 2>, spec: &DetectionSpec) -> Vec<(Quad, f32)> {
    let mask = probs.map(|p| *p > spec.threshold);
    let contours: Vec<_> = find_contours(mask.view(), RetrievalMode::External)
        .iter()
        .map(|poly| poly.iter().map(|p| p.to_f32()).collect::<Vec<_>>())
        .collect();
    rten::thread_pool().run(|| {
        contours
            .par_iter()
            .filter_map(|points| {
                let score = mean_inside(probs, points);
                if score < spec.box_threshold {
                    return None;
                }
                let mut rect = min_area_rect(&simplify_polygon(points, 1.0))?;
                let (w, h) = (rect.width(), rect.height());
                if f64::from(w.min(h)) < MIN_BOX_SIDE {
                    return None;
                }
                let grow = w * h * spec.unclip_ratio / (2.0 * (w + h));
                rect.resize(w + 2.0 * grow, h + 2.0 * grow);
                let quad = upright(rect.corners().map(|p| Point {
                    x: f64::from(p.x),
                    y: f64::from(p.y),
                }));
                Some((quad, score))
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
    use super::{bands, stitch, upright, BAND_OVERLAP, STRIDE};
    use crate::{Point, Quad};

    #[test]
    fn bands_cover_every_row_once_within_the_limit() {
        let (width, height, limit) = (1120, 1600, 700_000);
        // Ink everywhere but in the rows around 320.
        let all = bands(width, height, limit, |y| {
            usize::from(!(300..340).contains(&y))
        });
        assert!(all.len() > 1);
        let mut next = 0;
        for band in &all {
            assert_eq!(band.from, next);
            next = band.to;
            assert_eq!((band.bottom - band.top) % STRIDE, 0);
            assert!((band.bottom - band.top) * width <= limit);
            assert!(band.from - band.top <= BAND_OVERLAP);
        }
        assert_eq!(next, usize::MAX);
        assert_eq!(all[0].to, 320);
    }

    #[test]
    fn boxes_cut_by_a_band_are_joined() {
        let column = |x, top, height| (Quad::from_rect(x, top, 10.0, height), 0.5);
        let first = vec![column(0.0, 20.0, 180.0), column(12.0, 20.0, 60.0)];
        let second = vec![column(0.0, 100.0, 200.0), column(24.0, 120.0, 60.0)];
        let joined: Vec<_> = stitch(vec![first, second])
            .into_iter()
            .map(|q| q.0.bounds())
            .collect();
        assert_eq!(
            joined,
            [
                (0.0, 20.0, 10.0, 300.0),
                (12.0, 20.0, 22.0, 80.0),
                (24.0, 120.0, 34.0, 180.0)
            ]
        );
    }

    #[test]
    fn corners_are_ordered_clockwise_from_top_left() {
        let q = Quad::from_rect(1.0, 2.0, 30.0, 10.0);
        let p: [Point; 4] = q.0;
        assert_eq!(upright([p[2], p[0], p[3], p[1]]), q);
    }
}
