//! Convolutions that RTen 0.28 runs slowly on a CPU: depthwise ones, which
//! have no SIMD kernel there, and dense ones with few input channels.
//!
//! Input columns are read a vector at a time from padded copies of the input,
//! so that a stride or a border needs no special case in the inner loop.

use rayon::prelude::*;
use rten_simd::ops::{BitOps, NumOps};
use rten_simd::{Isa, SimdOp};
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};

/// Output columns handled at a time, two vectors of the widest instruction set.
const TILE: usize = 32;
/// Output channels of a dense convolution that share their input loads.
const LANES: usize = 4;
/// Fewest rows that are worth handing to another thread.
const MIN_BAND: usize = 8;
/// Fewest multiplications that are worth splitting between threads.
const SPLIT_WORK: usize = 200_000;

/// A 2D convolution with constant weights and no dilation.
pub(crate) struct Conv {
    kernel: [usize; 2],
    stride: [usize; 2],
    /// Top, left, bottom, right.
    pads: [usize; 4],
    depthwise: bool,
    in_channels: usize,
    out_channels: usize,
    /// Depthwise: one weight per tap and channel. Dense: one group of
    /// `LANES` weights per tap, for each group of output channels.
    weights: Vec<f32>,
    bias: Vec<f32>,
}

/// `out[i][x] = bias[i] + sum over taps t of weights[t][i] * input[offsets[t] + x]`.
/// The length of the outputs must be a multiple of `TILE`.
struct Rows<'a, const N: usize> {
    input: &'a [f32],
    offsets: &'a [usize],
    weights: &'a [[f32; N]],
    bias: [f32; N],
    out: [&'a mut [f32]; N],
}

impl<const N: usize> SimdOp for Rows<'_, N> {
    type Output = ();

    #[inline(always)]
    fn eval<I: Isa>(self, isa: I) {
        let ops = isa.f32();
        let lanes = ops.len();
        let Rows {
            input,
            offsets,
            weights,
            bias,
            mut out,
        } = self;
        let len = out[0].len();
        let mut x = 0;
        while x + 2 * lanes <= len {
            let mut sums = bias.map(
                #[inline(always)]
                |b| [ops.splat(b); 2],
            );
            for (&offset, weight) in offsets.iter().zip(weights) {
                let source = &input[offset + x..offset + x + 2 * lanes];
                let (low, high) = (ops.load(source), ops.load(&source[lanes..]));
                for i in 0..N {
                    let w = ops.splat(weight[i]);
                    sums[i][0] = ops.mul_add(low, w, sums[i][0]);
                    sums[i][1] = ops.mul_add(high, w, sums[i][1]);
                }
            }
            for (out, sum) in out.iter_mut().zip(sums) {
                ops.store(sum[0], &mut out[x..]);
                ops.store(sum[1], &mut out[x + lanes..]);
            }
            x += 2 * lanes;
        }
    }
}

/// The shape of one input channel after padding.
#[derive(Clone, Copy)]
struct Plane {
    rows: usize,
    /// Length of one of the `stride[1]` column phases of a row.
    phase: usize,
    stride_x: usize,
}

impl Plane {
    fn row_len(self) -> usize {
        self.phase * self.stride_x
    }

    fn len(self) -> usize {
        self.rows * self.row_len()
    }
}

impl Conv {
    /// `weights` is `[out, in / groups, height, width]`. `None` for a shape
    /// that this code does not handle, or that RTen is as fast at.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        weights: &[f32],
        shape: [usize; 4],
        bias: Option<Vec<f32>>,
        groups: usize,
        stride: [usize; 2],
        pads: [usize; 4],
    ) -> Option<Self> {
        let [out_channels, per_group, kh, kw] = shape;
        if weights.len() != shape.iter().product::<usize>() || kh * kw < 2 || stride.contains(&0) {
            return None;
        }
        let depthwise = groups > 1 && per_group == 1 && groups == out_channels;
        // Measured: with many input channels or a stride, RTen's dense
        // convolution is as fast.
        let dense = groups == 1 && stride == [1, 1] && per_group <= 96 && kh * kw <= 9;
        if !depthwise && !dense {
            return None;
        }
        let bias = bias.unwrap_or_else(|| vec![0.0; out_channels]);
        if bias.len() != out_channels {
            return None;
        }
        let weights = if depthwise {
            weights.to_vec()
        } else {
            let taps = per_group * kh * kw;
            let mut grouped = vec![0.0; out_channels.div_ceil(LANES) * taps * LANES];
            for (o, w) in weights.chunks_exact(taps).enumerate() {
                for (t, &w) in w.iter().enumerate() {
                    grouped[(o / LANES * taps + t) * LANES + o % LANES] = w;
                }
            }
            grouped
        };
        Some(Self {
            kernel: [kh, kw],
            stride,
            pads,
            depthwise,
            in_channels: if depthwise { out_channels } else { per_group },
            out_channels,
            weights,
            bias,
        })
    }

    fn output_size(&self, height: usize, width: usize) -> Option<[usize; 2]> {
        let [top, left, bottom, right] = self.pads;
        let size = |input: usize, pads: usize, kernel: usize, stride: usize| {
            Some((input + pads).checked_sub(kernel)? / stride + 1)
        };
        Some([
            size(height, top + bottom, self.kernel[0], self.stride[0])?,
            size(width, left + right, self.kernel[1], self.stride[1])?,
        ])
    }

    /// Copy one channel into a zeroed plane, columns split by phase.
    fn pad(&self, channel: &[f32], width: usize, plane: Plane, out: &mut [f32]) {
        let [top, left, ..] = self.pads;
        let stride = plane.stride_x;
        for (y, row) in channel.chunks_exact(width).enumerate() {
            let padded = &mut out[(y + top) * plane.row_len()..][..plane.row_len()];
            if stride == 1 {
                padded[left..left + width].copy_from_slice(row);
            } else {
                for (x, &v) in row.iter().enumerate() {
                    let x = x + left;
                    padded[x % stride * plane.phase + x / stride] = v;
                }
            }
        }
    }

    /// `input` is `[1, channels, height, width]`. `None` if it does not fit.
    pub fn run(&self, input: NdTensorView<f32, 4>) -> Option<NdTensor<f32, 4>> {
        let [batch, channels, height, width] = input.shape();
        if batch != 1 || channels != self.in_channels || height == 0 || width == 0 {
            return None;
        }
        let [out_h, out_w] = self.output_size(height, width)?;
        let [kh, kw] = self.kernel;
        let [sy, sx] = self.stride;
        let [top, left, bottom, right] = self.pads;
        let tiled = out_w.next_multiple_of(TILE);
        let plane = Plane {
            rows: (height + top + bottom).max((out_h - 1) * sy + kh),
            // Room for a whole tile past the last column.
            phase: (left + width + right)
                .div_ceil(sx)
                .max(tiled + kw.div_ceil(sx))
                + 1,
            stride_x: sx,
        };
        let input = input.to_contiguous();
        let data = input.data();
        let mut out = NdTensor::<f32, 4>::zeros([1, self.out_channels, out_h, out_w]);
        let output = out.data_mut()?;
        if output.is_empty() {
            return Some(out);
        }
        rten::thread_pool().run(|| {
            if self.depthwise {
                self.depthwise(data, [height, width], plane, output, [out_h, out_w]);
            } else {
                self.dense(data, [height, width], output, [out_h, out_w]);
            }
        });
        Some(out)
    }

    fn depthwise(
        &self,
        input: &[f32],
        [height, width]: [usize; 2],
        plane: Plane,
        output: &mut [f32],
        [out_h, out_w]: [usize; 2],
    ) {
        let [kh, kw] = self.kernel;
        let [sy, sx] = self.stride;
        let offsets: Vec<usize> = (0..kh)
            .flat_map(|y| (0..kw).map(move |x| y * plane.row_len() + x % sx * plane.phase + x / sx))
            .collect();
        let tiled = out_w.next_multiple_of(TILE);
        // Handing a small line to other threads costs more than it saves.
        let together = if output.len() * kh * kw < SPLIT_WORK {
            self.out_channels
        } else {
            1
        };
        output
            .par_chunks_mut(out_h * out_w)
            .zip(input.par_chunks(height * width))
            .zip(self.weights.par_chunks(kh * kw).zip(&self.bias))
            .with_min_len(together)
            .for_each_init(
                || (vec![0.0; plane.len()], vec![0.0; tiled]),
                |(padded, row), ((out, channel), (weights, &bias))| {
                    padded.fill(0.0);
                    self.pad(channel, width, plane, padded);
                    let weights = weights.as_chunks::<1>().0;
                    for (y, out) in out.chunks_exact_mut(out_w).enumerate() {
                        Rows {
                            input: &padded[y * sy * plane.row_len()..],
                            offsets: &offsets,
                            weights,
                            bias: [bias],
                            out: [row.as_mut_slice()],
                        }
                        .dispatch();
                        out.copy_from_slice(&row[..out_w]);
                    }
                },
            );
    }

    /// The rows under the kernel are gathered into one small block for each
    /// tile, which keeps them in the first level cache.
    fn dense(
        &self,
        input: &[f32],
        [height, width]: [usize; 2],
        output: &mut [f32],
        [out_h, out_w]: [usize; 2],
    ) {
        let [kh, kw] = self.kernel;
        let [top, left, ..] = self.pads;
        let channels = self.in_channels;
        let line = TILE + kw;
        let offsets: Vec<usize> = (0..channels)
            .flat_map(|c| (0..kh).flat_map(move |y| (0..kw).map(move |x| (c * kh + y) * line + x)))
            .collect();
        let taps = offsets.len();

        // A job is a band of rows of every output channel, so that a block is
        // gathered once for all of them. There are more jobs than threads, so
        // that none of them waits long.
        let band = out_h
            .div_ceil(4 * rayon::current_num_threads())
            .max(MIN_BAND);
        let mut planes: Vec<_> = output
            .chunks_mut(out_h * out_w)
            .map(|plane| plane.chunks_mut(band * out_w))
            .collect();
        let jobs: Vec<(usize, Vec<&mut [f32]>)> = (0..out_h)
            .step_by(band)
            .map(|first| {
                (
                    first,
                    planes.iter_mut().filter_map(Iterator::next).collect(),
                )
            })
            .collect();
        jobs.into_par_iter().for_each_init(
            || (vec![0.0; channels * kh * line], vec![0.0; LANES * TILE]),
            |(block, tile), (first, mut outs)| {
                for row in 0..outs[0].len() / out_w {
                    let y = first + row;
                    for x in (0..out_w).step_by(TILE) {
                        // The part of each block row that lies in the input.
                        let start = left.saturating_sub(x).min(line);
                        let from = (x + start).saturating_sub(left);
                        let len = (line - start).min(width.saturating_sub(from));
                        for (i, block) in block.chunks_exact_mut(line).enumerate() {
                            let (c, k) = (i / kh, i % kh);
                            block.fill(0.0);
                            if let Some(source) = (y + k).checked_sub(top).filter(|&r| r < height) {
                                let at = (c * height + source) * width + from;
                                block[start..start + len].copy_from_slice(&input[at..at + len]);
                            }
                        }
                        let used = TILE.min(out_w - x);
                        let groups = outs.chunks_mut(LANES).zip(self.bias.chunks(LANES));
                        let weights = self.weights.chunks_exact(taps * LANES);
                        for ((outs, biases), weights) in groups.zip(weights) {
                            let mut bias = [0.0; LANES];
                            bias[..biases.len()].copy_from_slice(biases);
                            let mut sums = tile.as_chunks_mut::<TILE>().0.iter_mut();
                            Rows {
                                input: block,
                                offsets: &offsets,
                                weights: weights.as_chunks::<LANES>().0,
                                bias,
                                out: std::array::from_fn(|_| {
                                    sums.next().expect("LANES tiles").as_mut_slice()
                                }),
                            }
                            .dispatch();
                            for (out, sum) in outs.iter_mut().zip(tile.as_chunks::<TILE>().0) {
                                out[row * out_w + x..][..used].copy_from_slice(&sum[..used]);
                            }
                        }
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use rten_tensor::prelude::*;
    use rten_tensor::NdTensor;

    use super::Conv;

    /// Small integers, so that every order of summation gives the same bits.
    fn values(n: usize, seed: usize) -> Vec<f32> {
        (0..n).map(|i| ((i * 7 + seed) % 11) as f32 - 5.0).collect()
    }

    fn check(
        [out_c, per_group, kh, kw]: [usize; 4],
        groups: usize,
        [sy, sx]: [usize; 2],
        pads: [usize; 4],
        [h, w]: [usize; 2],
    ) {
        let weights = values(out_c * per_group * kh * kw, 1);
        let bias = values(out_c, 2);
        let conv = Conv::new(
            &weights,
            [out_c, per_group, kh, kw],
            Some(bias.clone()),
            groups,
            [sy, sx],
            pads,
        )
        .expect("a handled shape");
        let in_c = per_group * groups;
        let data = values(in_c * h * w, 3);
        let input = NdTensor::from_data([1, in_c, h, w], data.clone());
        let out = conv.run(input.view()).expect("the input fits");
        let [top, left, bottom, right] = pads;
        let (out_h, out_w) = (
            (h + top + bottom - kh) / sy + 1,
            (w + left + right - kw) / sx + 1,
        );
        assert_eq!(out.shape(), [1, out_c, out_h, out_w]);
        for o in 0..out_c {
            for y in 0..out_h {
                for x in 0..out_w {
                    let mut sum = bias[o];
                    for c in 0..per_group {
                        let channel = if groups == 1 { c } else { o };
                        for ky in 0..kh {
                            for kx in 0..kw {
                                let (iy, ix) = (y * sy + ky, x * sx + kx);
                                if iy < top || iy >= top + h || ix < left || ix >= left + w {
                                    continue;
                                }
                                sum += weights[((o * per_group + c) * kh + ky) * kw + kx]
                                    * data[(channel * h + iy - top) * w + ix - left];
                            }
                        }
                    }
                    assert_eq!(out[[0, o, y, x]], sum, "channel {o} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn depthwise_matches_the_definition() {
        check([5, 1, 3, 3], 5, [1, 1], [1, 1, 1, 1], [7, 70]);
        check([3, 1, 7, 7], 3, [1, 1], [3, 3, 3, 3], [4, 33]);
        check([4, 1, 3, 3], 4, [2, 2], [1, 1, 1, 1], [9, 65]);
        check([3, 1, 5, 5], 3, [2, 1], [2, 2, 2, 2], [6, 31]);
        check([2, 1, 3, 3], 2, [1, 1], [0, 0, 0, 0], [3, 3]);
    }

    #[test]
    fn dense_matches_the_definition() {
        check([6, 3, 3, 3], 1, [1, 1], [1, 1, 1, 1], [5, 70]);
        check([8, 2, 2, 2], 1, [1, 1], [0, 0, 0, 0], [6, 33]);
        check([3, 5, 3, 3], 1, [1, 1], [1, 1, 1, 1], [4, 1]);
    }
}
