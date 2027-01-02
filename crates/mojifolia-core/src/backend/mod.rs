//! Direct RTen connection to PaddleOCR detection and recognition models.

mod conv;
mod ctc;
mod detect;
mod head;
mod image;
mod merge;
mod net;
mod ops;
pub(crate) use merge::{incomplete, merge};
mod orient;
mod pool;
mod recognize;
mod stacked;
mod stroke;

pub(crate) use detect::Detector;
pub(crate) use image::RgbImage;
pub(crate) use orient::Orienter;
pub(crate) use pool::{pool, run_options};
pub(crate) use recognize::{Forms, Reading, Recognizer};

use rten_tensor::{NdTensor, Tensor};

use crate::Error;

use net::Net;

fn load(bytes: Vec<u8>) -> Result<Net, Error> {
    Net::load(bytes)
}

/// For a model that is run on whole pages.
fn load_wide(bytes: Vec<u8>) -> Result<Net, Error> {
    Net::load_wide(bytes)
}

fn run(model: &Net, input: NdTensor<f32, 4>) -> Result<Tensor<f32>, Error> {
    model.run(input)
}
