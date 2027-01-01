//! Direct RTen connection to PaddleOCR detection and recognition models.

mod ctc;
mod detect;
mod image;
mod merge;
pub(crate) use merge::{incomplete, merge};
mod orient;
mod recognize;
mod stroke;

pub(crate) use detect::Detector;
pub(crate) use image::RgbImage;
pub(crate) use orient::Orienter;
pub(crate) use recognize::{Reading, Recognizer};

use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, Tensor};

use crate::Error;

fn load(bytes: Vec<u8>) -> Result<rten::Model, Error> {
    rten::Model::load(bytes).map_err(|e| Error::UnsupportedModel(e.to_string()))
}

fn run(model: &rten::Model, input: NdTensor<f32, 4>) -> Result<Tensor<f32>, Error> {
    let input: Tensor<f32> = input.into();
    model
        .run_one(input.view().into(), None)
        .map_err(|e| Error::Inference(e.to_string()))?
        .try_into()
        .map_err(|_| Error::UnsupportedModel("output is not a float tensor".into()))
}
