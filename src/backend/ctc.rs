//! Greedy CTC decoding. Class 0 is blank.
//!
//! The PaddleOCR recognizers often give a space a small but clear probability
//! while blank still wins the time step, so plain greedy decoding drops most
//! spaces between words. With a space threshold, such a space is restored
//! next to Latin text and numbers.

use crate::Error;

#[derive(Debug, PartialEq)]
pub(crate) struct Label<'a> {
    pub text: &'a str,
    /// First time step of the label.
    pub step: usize,
    pub score: f32,
    /// A space taken from the blank steps; its score is not a confidence in
    /// the reading and is left out of line scores.
    pub restored: bool,
}

/// `probs` holds `steps * classes` probabilities, row per time step.
pub(crate) fn decode<'a>(
    probs: &[f32],
    classes: usize,
    dictionary: &'a [String],
    append_space: bool,
    space_threshold: Option<f32>,
) -> Result<Vec<Label<'a>>, Error> {
    if classes != dictionary.len() + 1 + usize::from(append_space) {
        return Err(Error::DictionaryMismatch {
            labels: dictionary.len(),
            classes,
        });
    }
    let mut out = Vec::new();
    let mut previous = 0;
    // The blank step since the last label where a space was most likely.
    let mut weak: Option<(usize, f32)> = None;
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
            let last = out.last().map(|l: &Label| l.text);
            if let (Some((at, p)), Some(last)) = (weak.take(), last) {
                if may_space(last, text, p) {
                    out.push(Label {
                        text: " ",
                        step: at,
                        score: p,
                        restored: true,
                    });
                }
            }
            out.push(Label {
                text,
                step,
                score,
                restored: false,
            });
        } else if class == 0 && append_space {
            let space = row[classes - 1];
            if space_threshold.is_some_and(|t| space > t.max(weak.map_or(0.0, |w| w.1))) {
                weak = Some((step, space));
            }
        }
        previous = class;
    }
    Ok(out)
}

const DIGIT_SPACE: f32 = 0.2;

/// A space is only restored next to Latin letters and digits. Between two CJK
/// characters there is usually none, and restoring one between Hangul split
/// more words of real Korean documents than it repaired.
fn may_space(before: &str, after: &str, probability: f32) -> bool {
    let latin = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '%');
    let digit = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    // Signs, ranges and codes ("-20", "AB-012") are written closed up.
    let joins = |s: &str| matches!(s, "-" | "−" | "/");
    if before == " " || after == " " || joins(before) || joins(after) {
        return false;
    }
    // Splitting a number changes its meaning, so two digits need a clear
    // sign of a space, as after a subscript ("LD50 5000").
    if digit(before) && digit(after) {
        return probability > DIGIT_SPACE;
    }
    latin(before) || latin(after)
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
        let labels = decode(&probs, 5, &dict, true, None).unwrap();
        let text: String = labels.iter().map(|l| l.text).collect();
        assert_eq!(text, "ーー 🇯🇵\u{3000}");
        assert_eq!(labels[1].step, 4);
    }

    #[test]
    fn rejects_wrong_dictionary_size_and_nan() {
        let dict = dict();
        assert!(decode(&[0.0; 5], 5, &dict, false, None).is_err());
        assert!(decode(&[f32::NAN; 5], 5, &dict, true, None).is_err());
    }

    #[test]
    fn restores_a_likely_space_only_where_text_can_have_one() {
        let dict = ["A", "の", "값"].map(String::from).to_vec();
        // Blank wins the middle step, with some probability of a space.
        let read = |a: usize, b: usize, threshold| {
            let mut probs = one_hot(&[a, 0, b], 5);
            probs[5] = 0.99;
            probs[9] = 0.01;
            let labels = decode(&probs, 5, &dict, true, threshold).unwrap();
            labels.iter().map(|l| l.text).collect::<String>()
        };
        assert_eq!(read(1, 2, Some(0.005)), "A の");
        assert_eq!(read(2, 2, Some(0.005)), "のの");
        assert_eq!(read(3, 3, Some(0.005)), "값값");
        assert_eq!(read(1, 2, Some(0.05)), "Aの");
        assert_eq!(read(1, 2, None), "Aの");

        // A number is never split.
        let dict = ["1", "0"].map(String::from).to_vec();
        let mut probs = one_hot(&[1, 0, 2], 4);
        probs[4] = 0.99;
        probs[7] = 0.01;
        let labels = decode(&probs, 4, &dict, true, Some(0.005)).unwrap();
        assert_eq!(labels.len(), 2);
        probs[7] = 0.3;
        let labels = decode(&probs, 4, &dict, true, Some(0.005)).unwrap();
        assert_eq!(labels.len(), 3);
    }
}
