//! The last step of a recognizer: a bias and a softmax over thousands of
//! classes. RTen 0.28 runs it as one operator over the whole table, which does
//! not stay in the caches. Here each time step is done whole, in place.

use rayon::prelude::*;
use rten_simd::SimdOp;
use rten_vecmath::Softmax;

/// Add `bias` to every row of `table` and take the softmax of the row.
/// `table` holds rows as long as `bias`.
pub(crate) fn add_softmax(table: &mut [f32], bias: &[f32]) {
    table.par_chunks_mut(bias.len()).for_each(|row| {
        for (v, &b) in row.iter_mut().zip(bias) {
            *v += b;
        }
        Softmax::new_mut(row).dispatch();
    });
}

#[cfg(test)]
mod tests {
    use super::add_softmax;

    #[test]
    fn every_row_sums_to_one() {
        let bias: Vec<f32> = (0..100).map(|i| (i % 7) as f32 / 10.0).collect();
        let mut table: Vec<f32> = (0..300).map(|i| (i % 13) as f32 - 6.0).collect();
        let plain = table.clone();
        add_softmax(&mut table, &bias);
        for (row, plain) in table.chunks(100).zip(plain.chunks(100)) {
            let exps: Vec<f32> = plain
                .iter()
                .zip(&bias)
                .map(|(v, b)| (v + b).exp())
                .collect();
            let sum: f32 = exps.iter().sum();
            for (&got, exp) in row.iter().zip(exps) {
                assert!((got - exp / sum).abs() < 1e-6);
            }
        }
    }
}
