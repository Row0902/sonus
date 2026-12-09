//! Measures what the real microphone delivers, so capture problems are diagnosed from evidence.
//!
//! Ignored by default: it opens the device for about two seconds. Run it with
//! `cargo test --test live_capture -- --ignored --nocapture`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sonus::domain::audio::AudioFrame;
use sonus::domain::ports::AudioCapture;
use sonus::domain::ports::CaptureEvent;
use sonus::infrastructure::cpal_mic::CpalMicrophone;

#[test]
#[ignore = "opens the microphone for two seconds"]
fn the_capture_reports_its_start_latency_and_its_sample_rate() {
    let collected: Arc<Mutex<Vec<AudioFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_frames = Arc::clone(&collected);
    let mut microphone = CpalMicrophone::new();

    let opened = Instant::now();
    microphone
        .start(Box::new(move |frame| {
            if let CaptureEvent::Frame(frame) = frame {
                sink_frames.lock().expect("test mutex").push(frame);
            }
        }))
        .expect("the microphone opens");
    let open_latency = opened.elapsed();

    // Wait for the first frame, then measure one second of steady capture.
    let started = Instant::now();
    while collected.lock().expect("test mutex").is_empty() {
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "no audio arrived"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let first_frame_latency = opened.elapsed();

    let counting = Instant::now();
    let before = samples(&collected);
    std::thread::sleep(Duration::from_secs(2));
    let after = samples(&collected);
    let elapsed = counting.elapsed();

    microphone.stop().expect("the microphone closes");

    let delivered = after - before;
    println!("abrir el dispositivo: {open_latency:?}");
    println!("primer frame: {first_frame_latency:?}");
    println!(
        "muestras en {elapsed:?}: {delivered} ({:.0} por segundo)",
        delivered as f64 / elapsed.as_secs_f64()
    );

    // A second and a third cycle: the first open pays for process-level warm-up, and what the user
    // pays on every dictation is the later one.
    for round in 2..=3 {
        let collected: Arc<Mutex<Vec<AudioFrame>>> = Arc::new(Mutex::new(Vec::new()));
        let sink_frames = Arc::clone(&collected);
        let mut again = CpalMicrophone::new();
        let opened = Instant::now();
        again
            .start(Box::new(move |frame| {
                if let CaptureEvent::Frame(frame) = frame {
                    sink_frames.lock().expect("test mutex").push(frame);
                }
            }))
            .expect("the microphone opens again");
        while collected.lock().expect("test mutex").is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        println!("ronda {round}: primer frame en {:?}", opened.elapsed());
        again.stop().expect("the microphone closes");
    }

    // 16 kHz is what the engine and the model expect; a large gap here is lost audio.
    let rate = delivered as f64 / elapsed.as_secs_f64();
    assert!((rate - 16_000.0).abs() < 4_000.0, "captura a {rate:.0} Hz");
}

#[test]
#[ignore = "opens the microphone"]
fn warming_up_brings_the_first_frame_forward() {
    let collected: Arc<Mutex<Vec<AudioFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_frames = Arc::clone(&collected);
    let mut microphone = CpalMicrophone::new();

    let cold = Instant::now();
    microphone
        .start(Box::new(move |frame| {
            if let CaptureEvent::Frame(frame) = frame {
                sink_frames.lock().expect("test mutex").push(frame);
            }
        }))
        .expect("the microphone opens");
    while collected.lock().expect("test mutex").is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    let cold_latency = cold.elapsed();
    microphone.stop().expect("the microphone closes");

    // The cost the user pays on the first dictation, paid here instead.
    microphone.warm_up().expect("the microphone warms up");
    assert!(
        !microphone.is_capturing(),
        "warming must release the device"
    );

    let collected: Arc<Mutex<Vec<AudioFrame>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_frames = Arc::clone(&collected);
    let warm = Instant::now();
    microphone
        .start(Box::new(move |frame| {
            if let CaptureEvent::Frame(frame) = frame {
                sink_frames.lock().expect("test mutex").push(frame);
            }
        }))
        .expect("the microphone opens after warming");
    while collected.lock().expect("test mutex").is_empty() {
        std::thread::sleep(Duration::from_millis(2));
    }
    let warm_latency = warm.elapsed();
    microphone.stop().expect("the microphone closes");

    println!("en frío: {cold_latency:?} · precalentado: {warm_latency:?}");
    assert!(
        warm_latency < cold_latency / 2,
        "warming must halve the delay: {warm_latency:?} vs {cold_latency:?}"
    );
}

fn samples(frames: &Arc<Mutex<Vec<AudioFrame>>>) -> usize {
    frames
        .lock()
        .expect("test mutex")
        .iter()
        .map(|frame| frame.samples().len())
        .sum()
}
