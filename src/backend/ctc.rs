//! Greedy CTC decoding. Class 0 is blank.
//!
//! The PaddleOCR recognizers often give a space a small but clear probability
//! while blank still wins the time step, so plain greedy decoding drops most
//! spaces between words. With a space threshold, such a space is restored
//! next to Latin text and numbers.

use crate::cjk::{is_han, is_old_form};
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
    /// The old form that was read where the Japanese one replaced it.
    pub old: Option<&'a str>,
}

/// `probs` holds `steps * classes` probabilities, row per time step.
pub(crate) fn decode<'a>(
    probs: &[f32],
    classes: usize,
    dictionary: &'a [String],
    append_space: bool,
    space_threshold: Option<f32>,
    forms: Forms,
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
        let best = best_class(row)?;
        let (mut class, mut score) = best;
        let mut old = None;
        if !written(forms, dictionary, class) {
            // The general model reads all three scripts. Prefer the form of
            // the language when the model considered it too.
            let form = row
                .iter()
                .enumerate()
                .skip(1)
                .filter(|&(c, &p)| {
                    p > LANGUAGE_FORM
                        && written(forms, dictionary, c)
                        && same_kind(label_of(dictionary, class), label_of(dictionary, c))
                })
                .max_by(|a, b| a.1.total_cmp(b.1));
            if let Some((c, &p)) = form {
                let read = label_of(dictionary, class);
                let japanese = forms == Forms::Japanese;
                old = single(read)
                    .filter(|&c| japanese && is_old_form(c))
                    .map(|_| read);
                (class, score) = (c, p);
            }
        }
        // Digits and letters are often read in their wide form where the page
        // has the ordinary one: take the ordinary one if it was considered.
        if let Some(half) = single(label_of(dictionary, class)).and_then(narrow) {
            let found = (1..row.len()).find(|&i| single(label_of(dictionary, i)) == Some(half));
            if let Some(i) = found.filter(|&i| row[i] > NARROW_FORM) {
                (class, score) = (i, row[i]);
            }
        }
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
                        old: None,
                    });
                }
            }
            out.push(Label {
                text,
                step,
                score,
                restored: false,
                old,
            });
        } else if class == 0 && append_space {
            let space = row[classes - 1];
            if space_threshold.is_some_and(|t| space > t.max(weak.map_or(0.0, |w| w.1))) {
                weak = Some((step, space));
            }
        }
        previous = class;
    }
    look_alikes(&mut out, |step, label| {
        let class = dictionary.iter().position(|d| d == label)? + 1;
        Some((
            dictionary[class - 1].as_str(),
            probs[step * classes + class],
        ))
    });
    Ok(out)
}

/// Smallest probability at which a sign replaces one that looks the same.
const LOOK_ALIKE: f32 = 0.003;

/// Some signs differ from others by their place only. Where just one of them
/// can stand, take it if the model considered it: the litre of "mg/l", read as
/// "I" or "1", and the "<" before a number, read as "く". `considered` gives a
/// label and its probability at a time step.
fn look_alikes<'a>(
    labels: &mut [Label<'a>],
    considered: impl Fn(usize, &str) -> Option<(&'a str, f32)>,
) {
    let alphanumeric = |x: &str| x.chars().all(|c| c.is_ascii_alphanumeric());
    for i in 0..labels.len() {
        let (before, rest) = labels.split_at_mut(i);
        let Some((label, after)) = rest.split_first_mut() else {
            return;
        };
        let last = |n: usize| before.iter().rev().nth(n).map(|l| l.text);
        let meant = match label.text {
            "I" | "1" | "|" => {
                let per_gram = last(0) == Some("/") && last(1) == Some("g");
                let ends = after.first().is_none_or(|l| !alphanumeric(l.text));
                (per_gram && ends).then_some("l")
            }
            "く" | "〈" => {
                let next = after.iter().map(|l| l.text).find(|&x| x != " ");
                let number = next.is_some_and(|x| x.chars().all(|c| c.is_ascii_digit()));
                // A word such as "続く" may come before a number.
                let starts = last(0).is_none_or(|x| x.chars().all(|c| !c.is_alphanumeric()));
                (number && starts).then_some("<")
            }
            _ => None,
        };
        if let Some((text, p)) = meant.and_then(|sign| considered(label.step, sign)) {
            if p > LOOK_ALIKE {
                label.text = text;
            }
        }
    }
}

/// The first class with the highest probability.
fn best_class(row: &[f32]) -> Result<(usize, f32), Error> {
    // A recognizer has thousands of classes: fixed-size blocks let the
    // compiler use vector instructions.
    let mut max = [f32::MIN; 16];
    let mut finite = [true; 16];
    let (blocks, rest) = row.as_chunks::<16>();
    for block in blocks {
        for i in 0..16 {
            max[i] = if block[i] > max[i] { block[i] } else { max[i] };
            finite[i] &= block[i].is_finite();
        }
    }
    let mut high = max.into_iter().fold(f32::MIN, f32::max);
    let mut all_finite = finite.into_iter().all(|f| f);
    for &p in rest {
        high = high.max(p);
        all_finite &= p.is_finite();
    }
    if !all_finite {
        return Err(Error::Inference("non-finite recognizer output".into()));
    }
    let class = row.iter().position(|&p| p == high).unwrap_or(0);
    Ok((class, high))
}

fn label_of(dictionary: &[String], class: usize) -> &str {
    class
        .checked_sub(1)
        .and_then(|c| dictionary.get(c))
        .map_or(" ", String::as_str)
}

fn single(label: &str) -> Option<char> {
    let mut chars = label.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// Only another form of the same character may replace a reading: a Han
/// character another Han character, and the Chinese middle dot the Japanese
/// one. Signs such as "²" or "—" are never rewritten.
fn same_kind(read: &str, other: &str) -> bool {
    let han = |x| single(x).is_some_and(is_han);
    (han(read) && han(other)) || (read == "·" && other == "・")
}

/// Characters of Big5 that Traditional Chinese text normally writes another
/// way (淨).
const TRADITIONAL_VARIANTS: [&str; 1] = ["凈"];
/// Smallest probability at which the form of the language replaces another.
const LANGUAGE_FORM: f32 = 0.005;
/// Smallest probability at which an ordinary letter or digit replaces its wide
/// form.
const NARROW_FORM: f32 = 0.05;

/// The character forms that a language is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Forms {
    Any,
    Japanese,
    Traditional,
}

/// Whether the label can be written in the usual character set of the
/// language: Shift_JIS for Japanese and Big5 for Traditional Chinese.
fn written(forms: Forms, dictionary: &[String], class: usize) -> bool {
    let Some(x) = class.checked_sub(1).and_then(|c| dictionary.get(c)) else {
        return true;
    };
    match forms {
        Forms::Any => true,
        Forms::Japanese => !encoding_rs::SHIFT_JIS.encode(x).2,
        // Signs and letters are left alone: only Han characters have forms.
        Forms::Traditional => {
            !single(x).is_some_and(is_han)
                || !(TRADITIONAL_VARIANTS.contains(&x.as_str()) || encoding_rs::BIG5.encode(x).2)
        }
    }
}

/// The ordinary form of a wide digit, Latin letter or percent sign. Wide
/// punctuation is the usual one in CJK text and is kept.
fn narrow(c: char) -> Option<char> {
    matches!(c, '％' | '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ')
        .then(|| char::from_u32(u32::from(c) - 0xFEE0))
        .flatten()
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
    use super::{decode, Forms};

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
        let labels = decode(&probs, 5, &dict, true, None, Forms::Any).unwrap();
        let text: String = labels.iter().map(|l| l.text).collect();
        assert_eq!(text, "ーー 🇯🇵\u{3000}");
        assert_eq!(labels[1].step, 4);
    }

    #[test]
    fn the_first_of_equal_classes_wins_and_nan_is_rejected() {
        for n in [5, 16, 37] {
            let mut row = vec![0.1; n];
            row[n - 2] = 0.9;
            row[n - 1] = 0.9;
            assert_eq!(super::best_class(&row).unwrap(), (n - 2, 0.9));
            row[0] = f32::INFINITY;
            assert!(super::best_class(&row).is_err());
            row[0] = f32::NAN;
            assert!(super::best_class(&row).is_err());
        }
    }

    #[test]
    fn rejects_wrong_dictionary_size_and_nan() {
        let dict = dict();
        assert!(decode(&[0.0; 5], 5, &dict, false, None, Forms::Any).is_err());
        assert!(decode(&[f32::NAN; 5], 5, &dict, true, None, Forms::Any).is_err());
    }

    #[test]
    fn restores_a_likely_space_only_where_text_can_have_one() {
        let dict = ["A", "の", "값"].map(String::from).to_vec();
        // Blank wins the middle step, with some probability of a space.
        let read = |a: usize, b: usize, threshold| {
            let mut probs = one_hot(&[a, 0, b], 5);
            probs[5] = 0.99;
            probs[9] = 0.01;
            let labels = decode(&probs, 5, &dict, true, threshold, Forms::Any).unwrap();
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
        let labels = decode(&probs, 4, &dict, true, Some(0.005), Forms::Any).unwrap();
        assert_eq!(labels.len(), 2);
        probs[7] = 0.3;
        let labels = decode(&probs, 4, &dict, true, Some(0.005), Forms::Any).unwrap();
        assert_eq!(labels.len(), 3);
    }

    #[test]
    fn prefers_the_japanese_form_only_for_japanese_and_only_with_evidence() {
        // U+5242 is the simplified form of U+5264.
        let dict = ["剂", "剤"].map(String::from).to_vec();
        let read = |other: f32, japanese| {
            let probs = [0.0, 1.0 - other, other];
            let forms = if japanese {
                Forms::Japanese
            } else {
                Forms::Any
            };
            let labels = decode(&probs, 3, &dict, false, None, forms).unwrap();
            labels[0].text.to_owned()
        };
        assert_eq!(read(0.01, true), "剤");
        assert_eq!(read(0.01, false), "剂");
        assert_eq!(read(0.001, true), "剂");
    }

    #[test]
    fn prefers_ordinary_digits_and_traditional_forms_with_evidence() {
        let dict = ["％", "%", "凈", "淨", "参", "參"]
            .map(String::from)
            .to_vec();
        let mut probs = vec![0.0; 21];
        (probs[1], probs[2]) = (0.9, 0.1);
        (probs[10], probs[11]) = (0.99, 0.01);
        (probs[19], probs[20]) = (0.99, 0.01);
        let read = |forms| {
            let labels = decode(&probs, 7, &dict, false, None, forms).unwrap();
            labels.iter().map(|l| l.text).collect::<String>()
        };
        assert_eq!(read(Forms::Any), "%凈参");
        assert_eq!(read(Forms::Traditional), "%淨參");
    }

    #[test]
    fn keeps_signs_and_remembers_a_replaced_old_form() {
        let dict = ["²", "2", "稅", "税"].map(String::from).to_vec();
        let probs = [0.0, 0.8, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.2];
        let labels = decode(&probs, 5, &dict, false, None, Forms::Japanese).unwrap();
        assert_eq!(labels[0].text, "²");
        assert_eq!((labels[1].text, labels[1].old), ("税", Some("稅")));
    }

    #[test]
    fn a_sign_is_taken_over_its_look_alike_only_in_its_place() {
        let dict = ["g", "/", "I", "l", "く", "<", "1", "続"]
            .map(String::from)
            .to_vec();
        let read = |classes: &[usize], sign: f32| {
            let mut probs = one_hot(classes, 9);
            for (row, &class) in probs.chunks_mut(9).zip(classes) {
                match class {
                    3 | 7 => row[4] = sign,
                    5 => row[6] = sign,
                    _ => {}
                }
            }
            let labels = decode(&probs, 9, &dict, false, None, Forms::Any).unwrap();
            labels.iter().map(|l| l.text).collect::<String>()
        };
        assert_eq!(read(&[1, 2, 3], 0.01), "g/l");
        assert_eq!(read(&[1, 2, 7], 0.01), "g/l");
        assert_eq!(read(&[1, 2, 3], 0.001), "g/I");
        assert_eq!(read(&[1, 2, 7, 0, 7], 0.01), "g/11");
        assert_eq!(read(&[2, 3], 0.01), "/I");
        assert_eq!(read(&[5, 7], 0.01), "<1");
        assert_eq!(read(&[8, 5, 7], 0.01), "続く1");
    }
}
