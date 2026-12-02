//! The Silero VAD v4 model (as exported by k2-fsa: inputs `x`, `h`, `c`; outputs `prob`,
//! `new_h`, `new_c`): the speech probability of each window of 512 samples at 16 kHz.

use std::path::Path;

use ort::session::Session;
use ort::value::{DynValue, Tensor, TensorRef};

use crate::error::SpeechError;
use crate::util::onnx_runtime::open_session;

pub const WINDOW_SAMPLES: usize = 512;
const STATE_SHAPE: [usize; 3] = [2, 1, 64];
const STATE_ELEMENTS: usize = 2 * 64;

pub struct SileroModel {
    session: Session,
    hidden: DynValue,
    cell: DynValue,
}

impl SileroModel {
    pub fn load(path: &Path) -> Result<Self, SpeechError> {
        Ok(Self {
            session: open_session(path, 1)?,
            hidden: zero_state()?,
            cell: zero_state()?,
        })
    }

    pub fn reset(&mut self) -> Result<(), SpeechError> {
        self.hidden = zero_state()?;
        self.cell = zero_state()?;
        Ok(())
    }

    /// The probability that `window` (512 samples) holds speech.
    pub fn probability(&mut self, window: &[f32]) -> Result<f32, SpeechError> {
        let mut outputs = self.session.run(ort::inputs![
            "x" => TensorRef::from_array_view(([1, window.len()], window))?,
            "h" => &self.hidden,
            "c" => &self.cell,
        ])?;
        let mut take = |name: &str| {
            outputs
                .remove(name)
                .ok_or_else(|| SpeechError::Runtime(format!("silero vad gave no `{name}`")))
        };
        let probability = take("prob")?;
        let hidden = take("new_h")?;
        let cell = take("new_c")?;
        drop(outputs);
        self.hidden = hidden;
        self.cell = cell;
        let (_, values) = probability.try_extract_tensor::<f32>()?;
        values
            .first()
            .copied()
            .ok_or_else(|| SpeechError::Runtime("silero vad gave no probability".into()))
    }
}

fn zero_state() -> Result<DynValue, SpeechError> {
    Ok(Tensor::from_array((STATE_SHAPE, vec![0.0f32; STATE_ELEMENTS]))?.into_dyn())
}
