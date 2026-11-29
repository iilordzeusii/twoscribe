use crate::{audio, models, Turn};
use anyhow::{anyhow, bail, Result};
use sherpa_rs::diarize::{Diarize, DiarizeConfig};
use sherpa_rs::transducer::{TransducerConfig, TransducerRecognizer};
use std::path::Path;

const SR: usize = 16000;
const MAX_CHUNK: f32 = 20.0; // seconds per recognizer call (keeps Parakeet accurate and memory-light)

struct Piece {
    spk: usize,
    start: f32,
    end: f32,
}

/// Clustering cut-off for automatic speaker counting (higher = fewer speakers).
fn cluster_threshold() -> f32 {
    std::env::var("TWOSCRIBE_THRESHOLD").ok().and_then(|v| v.parse().ok()).unwrap_or(0.7)
}

pub fn default_threads() -> i32 {
    std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4).clamp(1, 16)
}

/// Transcribe `path` with speaker labels. `speakers` <= 0 means detect the number of speakers automatically.
pub fn run(path: &Path, speakers: i32, threads: i32, progress: &dyn Fn(&str, f32)) -> Result<Vec<Turn>> {
    if !models::ready() {
        bail!("models are not downloaded yet");
    }
    let p = models::paths();
    #[cfg(feature = "gpu")]
    let asr_provider = crate::gpu::activate()?;
    #[cfg(not(feature = "gpu"))]
    let asr_provider = "cpu".to_string();
    progress("Reading audio", 0.0);
    let samples = audio::decode_16k_mono(path)?;
    let dur = samples.len() as f32 / SR as f32;
    if dur < 0.5 {
        bail!("audio is too short");
    }

    progress("Finding who speaks when", 0.02);
    let mut dz = Diarize::new(
        p.seg.clone(),
        p.emb.clone(),
        DiarizeConfig {
            num_clusters: if speakers > 0 { Some(speakers) } else { None },
            threshold: Some(cluster_threshold()),
            min_duration_on: Some(0.3),
            min_duration_off: Some(0.5),
            provider: Some("cpu".into()),
            debug: false,
        },
    )
    .map_err(|e| anyhow!("cannot start speaker detection: {e}"))?;
    let segs = dz
        .compute(samples.clone(), Some(Box::new(move |done, total| {
            let _ = (done, total);
            0
        })))
        .unwrap_or_default();
    drop(dz);

    // Speaker numbers by order of first appearance.
    let mut order: Vec<i32> = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    for s in &segs {
        let idx = match order.iter().position(|&x| x == s.speaker) {
            Some(i) => i,
            None => {
                order.push(s.speaker);
                order.len() - 1
            }
        };
        let (st, en) = (s.start.max(0.0), s.end.min(dur));
        if en - st < 0.2 {
            continue;
        }
        // merge with previous piece of the same speaker when the gap is tiny
        if let Some(last) = pieces.last_mut() {
            if last.spk == idx + 1 && st - last.end < 0.6 {
                last.end = last.end.max(en);
                continue;
            }
        }
        pieces.push(Piece { spk: idx + 1, start: st, end: en });
    }
    if pieces.is_empty() {
        pieces.push(Piece { spk: 1, start: 0.0, end: dur });
    }

    // Split long pieces at quiet points.
    let mut jobs: Vec<Piece> = Vec::new();
    for pc in pieces {
        let mut st = pc.start;
        while pc.end - st > MAX_CHUNK + 4.0 {
            let cut = quietest(&samples, st + MAX_CHUNK - 6.0, st + MAX_CHUNK);
            jobs.push(Piece { spk: pc.spk, start: st, end: cut });
            st = cut;
        }
        jobs.push(Piece { spk: pc.spk, start: st, end: pc.end });
    }

    progress("Loading speech model (may take a minute the first time on GPU)", 0.05);
    let mut asr = TransducerRecognizer::new(TransducerConfig {
        encoder: p.enc.to_string_lossy().into(),
        decoder: p.dec.to_string_lossy().into(),
        joiner: p.joi.to_string_lossy().into(),
        tokens: p.tok.to_string_lossy().into(),
        model_type: "nemo_transducer".into(),
        num_threads: threads.max(1),
        sample_rate: SR as i32,
        feature_dim: 80,
        decoding_method: "greedy_search".into(),
        provider: Some(asr_provider),
        ..Default::default()
    })
    .map_err(|e| anyhow!("cannot load speech model: {e}"))?;

    let total: f32 = jobs.iter().map(|j| j.end - j.start).sum::<f32>().max(0.1);
    let mut done = 0.0f32;
    let mut turns: Vec<Turn> = Vec::new();
    for j in &jobs {
        let a = ((j.start * SR as f32) as usize).min(samples.len());
        let b = ((j.end * SR as f32) as usize).min(samples.len());
        if b <= a {
            continue;
        }
        // small padding of silence helps the recognizer at hard cuts
        let mut buf = vec![0.0f32; SR / 10];
        buf.extend_from_slice(&samples[a..b]);
        buf.extend(std::iter::repeat(0.0).take(SR / 10));
        let text = asr.transcribe(SR as u32, &buf).trim().to_string();
        done += j.end - j.start;
        progress("Transcribing", 0.1 + 0.9 * done / total);
        if text.is_empty() {
            continue;
        }
        match turns.last_mut() {
            Some(t) if t.speaker == j.spk => {
                t.text.push(' ');
                t.text.push_str(&text);
                t.end = j.end;
            }
            _ => turns.push(Turn { speaker: j.spk, start: j.start, end: j.end, text }),
        }
    }
    progress("Done", 1.0);
    Ok(turns)
}

/// Time (seconds) of the quietest 50 ms frame in [from, to].
fn quietest(x: &[f32], from: f32, to: f32) -> f32 {
    let frame = SR / 20;
    let a = (from.max(0.0) * SR as f32) as usize;
    let b = ((to * SR as f32) as usize).min(x.len().saturating_sub(frame));
    let (mut best, mut best_e) = (b, f32::MAX);
    let mut i = a;
    while i < b {
        let e: f32 = x[i..i + frame].iter().map(|v| v * v).sum();
        if e < best_e {
            best_e = e;
            best = i + frame / 2;
        }
        i += frame / 2;
    }
    best as f32 / SR as f32
}
