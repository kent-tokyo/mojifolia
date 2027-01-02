use rten_tensor::prelude::*;

use super::{ctc, load, run, stroke, RgbImage};
use crate::models::{Files, RecognizerSpec};
use crate::{CharSpan, Error, Quad};
pub(crate) use ctc::Forms;

pub(crate) struct Recognizer {
    model: super::Net,
    dictionary: Vec<String>,
    spec: RecognizerSpec,
}

pub(crate) struct Reading {
    pub text: String,
    pub chars: Vec<CharSpan>,
    /// Mean probability of the decoded labels. `None` for empty text.
    pub score: Option<f32>,
    /// The line was wider than the input limit and was squeezed.
    pub squeezed: bool,
    /// Byte position and old form of each reading replaced by the Japanese one.
    pub old_forms: Vec<(usize, String)>,
}

impl Recognizer {
    pub fn load(spec: &RecognizerSpec, files: &mut Files) -> Result<Self, Error> {
        Ok(Self {
            model: load(spec.model_bytes(files)?)?,
            dictionary: spec.dictionary(files)?,
            spec: spec.clone(),
        })
    }

    pub fn id(&self) -> &str {
        &self.spec.id
    }

    /// Read one line. `quad` is oriented so that text runs along its top edge.
    /// `forms` are the character forms to prefer.
    pub fn read(
        &self,
        image: RgbImage,
        quad: &Quad,
        max_width: usize,
        forms: Forms,
    ) -> Result<Reading, Error> {
        let height = self.spec.height;
        let natural = (height as f64 * quad.width() / quad.height().max(1.0)).ceil() as usize;
        let width = natural.clamp(1, max_width);
        let padded = width.max(self.spec.min_width.min(max_width));
        let crop = |scale: usize| {
            image.crop(
                quad,
                width * scale,
                height * scale,
                padded * scale,
                self.spec.channel_order,
                [0.5; 3],
                [0.5; 3],
            )
        };
        let input = self
            .spec
            .thicken_below
            .and_then(|limit| {
                let large = crop(2);
                stroke::is_thin(&large, width * 2, limit)
                    .then(|| stroke::thicken_and_halve(&large, width * 2))
            })
            .unwrap_or_else(|| crop(1));
        let output = run(&self.model, input)?;
        let &[1, steps, classes] = output.shape() else {
            return Err(Error::UnsupportedModel(
                "recognizer output is not [1, steps, classes]".into(),
            ));
        };
        // Borrow the output instead of copying it.
        let probs = output.to_contiguous();
        let labels = ctc::decode(
            probs.data(),
            classes,
            &self.dictionary,
            self.spec.append_space,
            self.spec.space_threshold,
            forms,
        )?;

        // Character positions are estimated from CTC time steps.
        let x_of =
            |step: usize| (step as f64 / steps as f64 * padded as f64 / width as f64).min(1.0);
        let mut text = String::new();
        let mut chars = Vec::new();
        let mut old_forms = Vec::new();
        for (i, label) in labels.iter().enumerate() {
            let start = text.len();
            text.push_str(label.text);
            if let Some(old) = label.old {
                old_forms.push((start, old.to_owned()));
            }
            let left = x_of(label.step);
            let right = labels.get(i + 1).map_or(1.0, |n| x_of(n.step));
            chars.push(CharSpan {
                start,
                end: text.len(),
                quad: Quad([
                    quad.at(left, 0.0),
                    quad.at(right, 0.0),
                    quad.at(right, 1.0),
                    quad.at(left, 1.0),
                ]),
                estimated: true,
                score: (!label.restored).then_some(label.score),
            });
        }
        let read: Vec<f32> = labels
            .iter()
            .filter(|l| !l.restored)
            .map(|l| l.score)
            .collect();
        let score = (!read.is_empty()).then(|| read.iter().sum::<f32>() / read.len() as f32);
        Ok(Reading {
            text,
            chars,
            score,
            squeezed: natural > max_width,
            old_forms,
        })
    }
}
