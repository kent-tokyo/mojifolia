//! Which way up is the page? PaddleClas document orientation classifier.

use rten_tensor::prelude::*;

use super::{load, run, RgbImage};
use crate::models::{ChannelOrder, OrientationSpec};
use crate::{Error, Quad};

const SHORT_SIDE: f64 = 256.0;
const CROP: f64 = 224.0;

pub(crate) struct Orienter {
    model: rten::Model,
    spec: OrientationSpec,
}

impl Orienter {
    pub fn load(spec: OrientationSpec) -> Result<Self, Error> {
        let model = load(spec.model_bytes()?)?;
        Ok(Self { model, spec })
    }

    pub fn spec(&self) -> &OrientationSpec {
        &self.spec
    }

    /// Class index (0 to 3, for 0, 90, 180, 270 degrees) and its probability.
    pub fn classify(&self, image: RgbImage) -> Result<(u8, f32), Error> {
        // The central square of the image after resizing its short side.
        let side = image.width.min(image.height) as f64 * CROP / SHORT_SIDE;
        let quad = Quad::from_rect(
            (image.width as f64 - side) / 2.0,
            (image.height as f64 - side) / 2.0,
            side,
            side,
        );
        let n = CROP as usize;
        let input = image.crop(
            &quad,
            n,
            n,
            n,
            ChannelOrder::Rgb,
            [0.485, 0.456, 0.406],
            [0.229, 0.224, 0.225],
        );
        let probs = run(&self.model, input)?.to_vec();
        if probs.len() != 4 || probs.iter().any(|p| !p.is_finite()) {
            return Err(Error::UnsupportedModel(
                "orientation model must output 4 probabilities".into(),
            ));
        }
        let (class, p) =
            probs.iter().enumerate().fold(
                (0, f32::MIN),
                |best, (i, &p)| {
                    if p > best.1 {
                        (i, p)
                    } else {
                        best
                    }
                },
            );
        Ok((class as u8, p))
    }
}
