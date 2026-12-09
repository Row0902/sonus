//! End-to-end transcription against a real multi-graph checkpoint, kept out of the default run.
//!
//! It needs three quarters of a gigabyte of downloaded weights, so it is ignored unless a caller
//! points `SONUS_GENAI_MODELS` at a models root that already holds them, `SONUS_GENAI_REPO` at the
//! repository id inside it (the one that publishes this checkpoint by default) and `SONUS_GENAI_WAV`
//! at a 16 kHz mono recording whose words are known.

#![cfg(feature = "asr-onnx")]

use std::path::PathBuf;

use sonus::domain::audio::AudioFrame;
use sonus::domain::model::RepoId;
use sonus::domain::ports::AsrEngine;
use sonus::infrastructure::adapters::OnnxEngine;

#[tokio::test]
#[ignore = "needs a downloaded 755 MB checkpoint and a reference recording"]
async fn a_reference_recording_is_transcribed_through_the_production_adapter() {
    let root = std::env::var("SONUS_GENAI_MODELS")
        .map(PathBuf::from)
        .expect("SONUS_GENAI_MODELS must point at a models root");
    let repository = std::env::var("SONUS_GENAI_REPO")
        .unwrap_or_else(|_| "onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4".to_owned());
    let recording = std::env::var("SONUS_GENAI_WAV")
        .map(PathBuf::from)
        .expect("SONUS_GENAI_WAV must point at a 16 kHz mono recording");
    let repo = RepoId::parse(&repository).expect("valid id");
    let samples = read_wav(&recording);

    let mut engine = OnnxEngine::new(root, None);
    engine.load(&repo).await.expect("the checkpoint loads");
    assert!(engine.is_loaded());

    engine
        .push_audio(AudioFrame::new(samples))
        .await
        .expect("the audio is buffered");
    let outcome = engine.finish().await.expect("the checkpoint transcribes");
    let text = outcome.text().to_owned();
    println!("TEXTO: {text}");

    let lowered = text.to_lowercase();
    assert!(lowered.contains("fellow americans"), "{text}");
    assert!(lowered.contains("country"), "{text}");
    assert!(
        !lowered.contains('<'),
        "control tokens never reach the text: {text}"
    );
}

fn read_wav(path: &std::path::Path) -> Vec<f32> {
    let bytes = std::fs::read(path).expect("the reference recording is readable");
    let data = bytes
        .windows(4)
        .position(|window| window == b"data")
        .expect("the recording has a data chunk");
    bytes[data + 8..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
        .collect()
}
