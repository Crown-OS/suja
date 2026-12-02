//! The five graphs of Pocket TTS and their recurrent states: the Mimi encoder (reference
//! voice to latents), the text conditioner (token ids to embeddings), the main language
//! model (one step of conditioning and the end-of-speech logit), the flow model (noise to
//! the next latent frame) and the Mimi decoder (latent frames to 24 kHz audio).

use std::borrow::Cow;
use std::path::Path;

use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorElementType, TensorRef, ValueType};

use crate::error::SpeechError;
use crate::models::require;
use crate::util::onnx_runtime::open_session;

pub const LATENT_WIDTH: usize = 32;
pub const EMBEDDING_WIDTH: usize = 1024;

/// One recurrent state input of a graph. Its output follows the outputs that are not
/// states, in the same order.
struct StateInput {
    name: String,
    element: TensorElementType,
    shape: Vec<i64>,
}

pub struct PocketModel {
    encoder: Session,
    text_conditioner: Session,
    main: Session,
    flow: Session,
    decoder: Session,
    main_states: Vec<StateInput>,
    decoder_states: Vec<StateInput>,
    main_names: Names,
    decoder_names: Names,
}

/// The input and output names of a graph, in order.
struct Names {
    inputs: Vec<String>,
    outputs: Vec<String>,
}

impl Names {
    fn of(session: &Session) -> Self {
        let names =
            |outlets: &[ort::value::Outlet]| outlets.iter().map(|o| o.name().to_owned()).collect();
        Self {
            inputs: names(session.inputs()),
            outputs: names(session.outputs()),
        }
    }
}

/// The states of one graph, fed back into it at each run.
pub struct States(Vec<DynValue>);

impl PocketModel {
    pub fn load(directory: &Path, threads: usize) -> Result<Self, SpeechError> {
        let quantized = directory.join("lm_main.int8.onnx").exists();
        let variant = |stem: &str| {
            if quantized {
                format!("{stem}.int8.onnx")
            } else {
                format!("{stem}.onnx")
            }
        };
        let open = |name: &str| open_session(require(&directory.join(name))?, threads);
        let main = open(&variant("lm_main"))?;
        let decoder = open(&variant("decoder"))?;
        Ok(Self {
            main_states: state_inputs(&main, 2)?,
            decoder_states: state_inputs(&decoder, 1)?,
            main_names: Names::of(&main),
            decoder_names: Names::of(&decoder),
            encoder: open("encoder.onnx")?,
            text_conditioner: open("text_conditioner.onnx")?,
            flow: open(&variant("lm_flow"))?,
            main,
            decoder,
        })
    }

    pub fn main_states(&self) -> Result<States, SpeechError> {
        zero_states(&self.main_states)
    }

    pub fn decoder_states(&self) -> Result<States, SpeechError> {
        zero_states(&self.decoder_states)
    }

    /// The latents of 24 kHz reference audio, which give the voice: `[1, frames, 1024]`.
    pub fn encode_voice(&mut self, audio: &[f32]) -> Result<(Vec<i64>, Vec<f32>), SpeechError> {
        let outputs = self.encoder.run(ort::inputs![TensorRef::from_array_view((
            [1, 1, audio.len()],
            audio
        ))?])?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>()?;
        Ok((shape.to_vec(), values.to_vec()))
    }

    /// The embeddings of the token ids of a piece of text.
    pub fn condition_text(&mut self, token_ids: &[i64]) -> Result<DynValue, SpeechError> {
        let mut outputs = self
            .text_conditioner
            .run(ort::inputs![TensorRef::from_array_view((
                [1, token_ids.len()],
                token_ids
            ))?])?;
        outputs
            .remove("embeddings")
            .ok_or_else(|| SpeechError::Runtime("the text conditioner gave no embeddings".into()))
    }

    /// One run of the main model over `sequence` (`[1, frames, 32]`) and `embeddings`
    /// (`[1, length, 1024]`). Returns the conditioning of the last frame and the end logit.
    pub fn step_main(
        &mut self,
        sequence: SessionInputValue<'_>,
        embeddings: SessionInputValue<'_>,
        states: &mut States,
    ) -> Result<(Vec<f32>, f32), SpeechError> {
        let names = &self.main_names.inputs;
        let mut inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> =
            Vec::with_capacity(names.len());
        inputs.push((Cow::Borrowed(names[0].as_str()), sequence));
        inputs.push((Cow::Borrowed(names[1].as_str()), embeddings));
        for (name, state) in names[2..].iter().zip(&states.0) {
            inputs.push((Cow::Borrowed(name.as_str()), state.into()));
        }
        let mut outputs = self.main.run(inputs)?;
        let output_names = &self.main_names.outputs;
        let conditioning = take(&mut outputs, &output_names[0])?;
        let end_logit = take(&mut outputs, &output_names[1])?;
        let next_states = output_names[2..]
            .iter()
            .map(|name| take(&mut outputs, name))
            .collect::<Result<Vec<_>, _>>()?;
        drop(outputs);
        states.0 = next_states;
        let (_, conditioning) = conditioning.try_extract_tensor::<f32>()?;
        let (_, end_logit) = end_logit.try_extract_tensor::<f32>()?;
        let end_logit = end_logit
            .first()
            .copied()
            .ok_or_else(|| SpeechError::Runtime("the main model gave no end logit".into()))?;
        Ok((conditioning.to_vec(), end_logit))
    }

    /// The direction of the flow from `x` at time `s` to time `t`, under `conditioning`.
    pub fn flow_direction(
        &mut self,
        conditioning: &[f32],
        s: f32,
        t: f32,
        x: &[f32],
    ) -> Result<Vec<f32>, SpeechError> {
        let s = [s];
        let t = [t];
        let outputs = self.flow.run(ort::inputs![
            "c" => TensorRef::from_array_view(([1, conditioning.len()], conditioning))?,
            "s" => TensorRef::from_array_view(([1, 1], &s[..]))?,
            "t" => TensorRef::from_array_view(([1, 1], &t[..]))?,
            "x" => TensorRef::from_array_view(([1, x.len()], x))?,
        ])?;
        let (_, direction) = outputs[0].try_extract_tensor::<f32>()?;
        Ok(direction.to_vec())
    }

    /// Decodes latent frames (`frames * 32` values) to audio.
    pub fn decode(
        &mut self,
        latents: &[f32],
        states: &mut States,
    ) -> Result<Vec<f32>, SpeechError> {
        let names = &self.decoder_names.inputs;
        let frames = latents.len() / LATENT_WIDTH;
        let mut inputs: Vec<(Cow<'_, str>, SessionInputValue<'_>)> =
            Vec::with_capacity(names.len());
        inputs.push((
            Cow::Borrowed(names[0].as_str()),
            TensorRef::from_array_view(([1, frames, LATENT_WIDTH], latents))?.into(),
        ));
        for (name, state) in names[1..].iter().zip(&states.0) {
            inputs.push((Cow::Borrowed(name.as_str()), state.into()));
        }
        let mut outputs = self.decoder.run(inputs)?;
        let output_names = &self.decoder_names.outputs;
        let audio = take(&mut outputs, &output_names[0])?;
        let next_states = output_names[1..]
            .iter()
            .map(|name| take(&mut outputs, name))
            .collect::<Result<Vec<_>, _>>()?;
        drop(outputs);
        states.0 = next_states;
        let (_, audio) = audio.try_extract_tensor::<f32>()?;
        Ok(audio.to_vec())
    }
}

fn take(
    outputs: &mut ort::session::SessionOutputs<'_>,
    name: &str,
) -> Result<DynValue, SpeechError> {
    outputs
        .remove(name)
        .ok_or_else(|| SpeechError::Runtime(format!("Pocket TTS gave no `{name}`")))
}

/// The state inputs of `session`: every input after the first `skip`.
fn state_inputs(session: &Session, skip: usize) -> Result<Vec<StateInput>, SpeechError> {
    session
        .inputs()
        .iter()
        .skip(skip)
        .map(|input| match input.dtype() {
            ValueType::Tensor { ty, shape, .. } => Ok(StateInput {
                name: input.name().to_owned(),
                element: *ty,
                shape: shape
                    .iter()
                    .map(|dimension| if *dimension < 0 { 1 } else { *dimension })
                    .collect(),
            }),
            other => Err(SpeechError::Runtime(format!(
                "state `{}` is not a tensor: {other:?}",
                input.name()
            ))),
        })
        .collect()
}

fn zero_states(inputs: &[StateInput]) -> Result<States, SpeechError> {
    inputs
        .iter()
        .map(|input| {
            let elements = input
                .shape
                .iter()
                .map(|dimension| usize::try_from(*dimension).unwrap_or(0))
                .product();
            let shape = input.shape.clone();
            let value = match input.element {
                TensorElementType::Float32 => {
                    Tensor::from_array((shape, vec![0f32; elements]))?.into_dyn()
                }
                TensorElementType::Int64 => {
                    Tensor::from_array((shape, vec![0i64; elements]))?.into_dyn()
                }
                TensorElementType::Bool => {
                    Tensor::from_array((shape, vec![false; elements]))?.into_dyn()
                }
                other => {
                    return Err(SpeechError::Runtime(format!(
                        "state `{}` has the element type {other:?}",
                        input.name
                    )));
                }
            };
            Ok(value)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(States)
}
