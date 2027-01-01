//! Thickens thin pen strokes, which fade when a line is shrunk to the input
//! height of the recognizer. Used only when a manifest asks for it.

use rten_tensor::prelude::*;
use rten_tensor::NdTensor;

/// Whether the ink of a normalized NCHW line image is thinner than `limit`
/// pixels: the median length of the dark horizontal runs. `width` excludes the
/// padding.
pub(crate) fn is_thin(image: &NdTensor<f32, 4>, width: usize, limit: f32) -> bool {
    let height = image.size(2);
    let grey = |y: usize, x: usize| {
        (image[[0, 0, y, x]] + image[[0, 1, y, x]] + image[[0, 2, y, x]]) / 3.0
    };
    let mut values: Vec<f32> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (y, x)))
        .map(|(y, x)| grey(y, x))
        .collect();
    if values.is_empty() {
        return false;
    }
    let darkest = values.iter().copied().fold(f32::MAX, f32::min);
    let middle = values.len() / 2;
    let (_, &mut paper, _) = values.select_nth_unstable_by(middle, f32::total_cmp);
    // Light text on a dark ground, or no contrast: leave it alone.
    if paper < 0.0 || paper - darkest < 0.3 {
        return false;
    }
    let threshold = (paper + darkest) / 2.0;
    let mut runs = Vec::new();
    for y in 0..height {
        let mut run = 0u32;
        for x in 0..=width {
            if x < width && grey(y, x) < threshold {
                run += 1;
            } else if run > 0 {
                runs.push(run);
                run = 0;
            }
        }
    }
    if runs.is_empty() {
        return false;
    }
    let middle = runs.len() / 2;
    let (_, &mut median, _) = runs.select_nth_unstable(middle);
    (median as f32) < limit
}

/// Grow dark strokes by one pixel on each side, then halve the image. `width`
/// excludes the padding, which stays zero.
pub(crate) fn thicken_and_halve(image: &NdTensor<f32, 4>, width: usize) -> NdTensor<f32, 4> {
    let (height, padded) = (image.size(2), image.size(3));
    let mut out = NdTensor::zeros([1, 3, height / 2, padded / 2]);
    for c in 0..3 {
        let darkest = |y: usize, x: usize| {
            let mut v = f32::MAX;
            for ny in y.saturating_sub(1)..(y + 2).min(height) {
                for nx in x.saturating_sub(1)..(x + 2).min(width) {
                    v = v.min(image[[0, c, ny, nx]]);
                }
            }
            v
        };
        for y in 0..height / 2 {
            for x in 0..width / 2 {
                out[[0, c, y, x]] = (darkest(2 * y, 2 * x)
                    + darkest(2 * y, 2 * x + 1)
                    + darkest(2 * y + 1, 2 * x)
                    + darkest(2 * y + 1, 2 * x + 1))
                    / 4.0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{is_thin, thicken_and_halve};
    use rten_tensor::prelude::*;
    use rten_tensor::NdTensor;

    /// White 16x16 line image with one dark column, `stroke` pixels wide.
    fn line(stroke: usize) -> NdTensor<f32, 4> {
        let mut image = NdTensor::zeros([1, 3, 16, 16]);
        for c in 0..3 {
            for y in 0..16 {
                for x in 0..16 {
                    image[[0, c, y, x]] = if (6..6 + stroke).contains(&x) {
                        -1.0
                    } else {
                        1.0
                    };
                }
            }
        }
        image
    }

    #[test]
    fn only_thin_strokes_are_found() {
        assert!(is_thin(&line(1), 16, 3.0));
        assert!(!is_thin(&line(4), 16, 3.0));
        assert!(!is_thin(&line(0), 16, 3.0));
    }

    #[test]
    fn thickening_darkens_and_halves() {
        let out = thicken_and_halve(&line(1), 16);
        assert_eq!((out.size(2), out.size(3)), (8, 8));
        // Columns 5 to 7 turn dark: half of pixel 2 and all of pixel 3.
        assert_eq!(out[[0, 0, 0, 2]], 0.0);
        assert_eq!(out[[0, 0, 0, 3]], -1.0);
        assert_eq!(out[[0, 0, 0, 4]], 1.0);
    }
}
