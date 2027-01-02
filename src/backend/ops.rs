//! Element-wise operators, joins and pooling that RTen 0.28 runs on one
//! thread. On the large feature maps of the detector that shows, so they are
//! run here, split between the threads.

use rayon::prelude::*;
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

/// Values handed to another thread at a time.
const CHUNK: usize = 32 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wide {
    Add,
    Mul,
    /// Along the channels.
    Concat,
    /// A 2x2 window moved by one, padded at the bottom and right so that the
    /// size stays.
    MaxPool,
}

impl Wide {
    /// `None` if the inputs have a shape that this code does not handle.
    pub fn run(self, inputs: &[NdTensorView<f32, 4>]) -> Option<NdTensor<f32, 4>> {
        rten::thread_pool().run(|| match (self, inputs) {
            (Wide::Add, [a, b]) => each(*a, *b, |x, y| x + y),
            (Wide::Mul, [a, b]) => each(*a, *b, |x, y| x * y),
            (Wide::Concat, _) => concat(inputs),
            (Wide::MaxPool, [a]) => max_pool(*a),
            _ => None,
        })
    }
}

/// `op` on two tensors of one shape, or on a tensor and one value per channel.
fn each(
    a: NdTensorView<f32, 4>,
    b: NdTensorView<f32, 4>,
    op: impl Fn(f32, f32) -> f32 + Sync,
) -> Option<NdTensor<f32, 4>> {
    // Addition and multiplication do not care which side the smaller one is.
    let (a, b) = if a.len() < b.len() { (b, a) } else { (a, b) };
    let shape = a.shape();
    let [n, c, h, w] = shape;
    let per_channel = b.shape() == [n, c, 1, 1];
    if n != 1 || !(per_channel || b.shape() == shape) {
        return None;
    }
    let (a, b) = (a.to_contiguous(), b.to_contiguous());
    let (a, b) = (a.data(), b.data());
    let mut out = NdTensor::<f32, 4>::zeros(shape);
    let data = out.data_mut()?;
    if data.is_empty() {
        return Some(out);
    }
    if per_channel {
        data.par_chunks_mut(h * w)
            .zip(a.par_chunks(h * w))
            .zip(b)
            .for_each(|((out, a), &b)| {
                for (out, &a) in out.iter_mut().zip(a) {
                    *out = op(a, b);
                }
            });
    } else {
        data.par_chunks_mut(CHUNK)
            .zip(a.par_chunks(CHUNK))
            .zip(b.par_chunks(CHUNK))
            .for_each(|((out, a), b)| {
                for ((out, &a), &b) in out.iter_mut().zip(a).zip(b) {
                    *out = op(a, b);
                }
            });
    }
    Some(out)
}

fn concat(inputs: &[NdTensorView<f32, 4>]) -> Option<NdTensor<f32, 4>> {
    let [_, _, h, w] = inputs.first()?.shape();
    let fits = |t: &NdTensorView<f32, 4>| matches!(t.shape(), [1, _, th, tw] if th == h && tw == w);
    if !inputs.iter().all(fits) {
        return None;
    }
    let channels = inputs.iter().map(|t| t.shape()[1]).sum();
    let mut out = NdTensor::<f32, 4>::zeros([1, channels, h, w]);
    let mut rest = out.data_mut()?;
    for input in inputs {
        let input = input.to_contiguous();
        let input = input.data();
        let (part, after) = rest.split_at_mut(input.len());
        part.par_chunks_mut(CHUNK)
            .zip(input.par_chunks(CHUNK))
            .for_each(|(out, input)| out.copy_from_slice(input));
        rest = after;
    }
    Some(out)
}

fn max_pool(input: NdTensorView<f32, 4>) -> Option<NdTensor<f32, 4>> {
    let shape = input.shape();
    let [n, _, h, w] = shape;
    if n != 1 {
        return None;
    }
    let input = input.to_contiguous();
    let input = input.data();
    let mut out = NdTensor::<f32, 4>::zeros(shape);
    let data = out.data_mut()?;
    if data.is_empty() {
        return Some(out);
    }
    data.par_chunks_mut(w).enumerate().for_each(|(i, out)| {
        // Row `y` of the channel that starts at `first`.
        let (first, y) = (i / h * h, i % h);
        let upper = &input[(first + y) * w..][..w];
        let lower = &input[(first + (y + 1).min(h - 1)) * w..][..w];
        for (x, out) in out.iter_mut().enumerate() {
            let next = (x + 1).min(w - 1);
            *out = upper[x].max(upper[next]).max(lower[x]).max(lower[next]);
        }
    });
    Some(out)
}

#[cfg(test)]
mod tests {
    use rten_tensor::prelude::*;
    use rten_tensor::NdTensor;

    use super::Wide;

    fn tensor(shape: [usize; 4], data: &[f32]) -> NdTensor<f32, 4> {
        NdTensor::from_data(shape, data.to_vec())
    }

    #[test]
    fn matches_the_definition() {
        let a = tensor([1, 2, 2, 2], &[1.0, 5.0, 2.0, 3.0, 8.0, 0.0, 4.0, 9.0]);
        let scale = tensor([1, 2, 1, 1], &[2.0, 10.0]);
        let run = |op: Wide, inputs: &[&NdTensor<f32, 4>]| {
            let views: Vec<_> = inputs.iter().map(|t| t.view()).collect();
            op.run(&views).expect("the inputs fit").to_vec()
        };
        let doubled: Vec<f32> = a.to_vec().iter().map(|v| v * 2.0).collect();
        assert_eq!(run(Wide::Add, &[&a, &a]), doubled);
        let scaled = [2.0, 10.0, 4.0, 6.0, 80.0, 0.0, 40.0, 90.0];
        assert_eq!(run(Wide::Mul, &[&a, &scale]), scaled);
        assert_eq!(run(Wide::Mul, &[&scale, &a]), scaled);
        let joined = run(Wide::Concat, &[&a, &a]);
        assert_eq!(joined, [a.to_vec(), a.to_vec()].concat());
        let pooled = run(Wide::MaxPool, &[&a]);
        assert_eq!(pooled, [5.0, 5.0, 3.0, 3.0, 9.0, 9.0, 9.0, 9.0]);
    }
}
