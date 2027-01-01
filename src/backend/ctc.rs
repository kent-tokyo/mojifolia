//! Greedy CTC decoding. Class 0 is blank.

use crate::Error;

#[derive(Debug, PartialEq)]
pub(crate) struct Label<'a> {
    pub text: &'a str,
    /// First time step of the label.
    pub step: usize,
    pub score: f32,
}

/// `probs` holds `steps * classes` probabilities, row per time step.
pub(crate) fn decode<'a>(
    probs: &[f32],
    classes: usize,
    dictionary: &'a [String],
    append_space: bool,
) -> Result<Vec<Label<'a>>, Error> {
    if classes != dictionary.len() + 1 + usize::from(append_space) {
        return Err(Error::DictionaryMismatch {
            labels: dictionary.len(),
            classes,
        });
    }
    let mut out = Vec::new();
    let mut previous = 0;
    for (step, row) in probs.chunks_exact(classes).enumerate() {
        let mut best = (0, f32::MIN);
        for (class, &p) in row.iter().enumerate() {
            if !p.is_finite() {
                return Err(Error::Inference("non-finite recognizer output".into()));
            }
            if p > best.1 {
                best = (class, p);
            }
        }
        let (class, score) = best;
        if class != 0 && class != previous {
            let text = dictionary.get(class - 1).map_or(" ", String::as_str);
            out.push(Label { text, step, score });
        }
        previous = class;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::decode;

    fn one_hot(classes: &[usize], n: usize) -> Vec<f32> {
        classes
            .iter()
            .flat_map(|&c| (0..n).map(move |i| f32::from(u8::from(i == c))))
            .collect()
    }

    fn dict() -> Vec<String> {
        ["ー", "🇯🇵", "\u{3000}"].map(String::from).to_vec()
    }

    #[test]
    fn collapses_repeats_and_keeps_doubles_separated_by_blank() {
        let dict = dict();
        let probs = one_hot(&[0, 1, 1, 0, 1, 4, 4, 2, 3, 0], 5);
        let labels = decode(&probs, 5, &dict, true).unwrap();
        let text: String = labels.iter().map(|l| l.text).collect();
        assert_eq!(text, "ーー 🇯🇵\u{3000}");
        assert_eq!(labels[1].step, 4);
    }

    #[test]
    fn rejects_wrong_dictionary_size_and_nan() {
        let dict = dict();
        assert!(decode(&[0.0; 5], 5, &dict, false).is_err());
        assert!(decode(&[f32::NAN; 5], 5, &dict, true).is_err());
    }
}
