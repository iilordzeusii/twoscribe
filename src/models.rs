use anyhow::{anyhow, bail, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;

const BASE: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download";

struct Item {
    label: &'static str,
    url: &'static str,
    sha256: &'static str,
    /// (path inside archive, file name to store). Empty = the download itself is the model file.
    extract: &'static [(&'static str, &'static str)],
    single_name: &'static str,
}

#[cfg(not(feature = "gpu"))]
const ASR_LABEL: &str = "Speech recognition model (NVIDIA Parakeet TDT 0.6B v2)";
#[cfg(not(feature = "gpu"))]
const ASR_URL: &str = "asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8.tar.bz2";
#[cfg(not(feature = "gpu"))]
const ASR_SHA: &str = "6fc4426b54aa549a0019b8a75b8dea59164e71790a37ac56a045ad57f915f714";
#[cfg(not(feature = "gpu"))]
const ASR_EXTRACT: [(&str, &str); 4] = [
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/encoder.int8.onnx", "asr-encoder.onnx"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/decoder.int8.onnx", "asr-decoder.onnx"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/joiner.int8.onnx", "asr-joiner.onnx"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/tokens.txt", "asr-tokens.txt"),
];

// GPU build: the fp16 model (int8 layers do not run on the GPU).
#[cfg(feature = "gpu")]
const ASR_LABEL: &str = "Speech recognition model (NVIDIA Parakeet TDT 0.6B v2, fp16 for GPU)";
#[cfg(feature = "gpu")]
const ASR_URL: &str = "asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-fp16.tar.bz2";
#[cfg(feature = "gpu")]
const ASR_SHA: &str = "37f67a1a6c942dae27d345ee395fbd19e25ee48996faf70fca25779026054cf0";
#[cfg(feature = "gpu")]
const ASR_EXTRACT: [(&str, &str); 4] = [
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-fp16/encoder.fp16.onnx", "asr-encoder.onnx"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-fp16/decoder.fp16.onnx", "asr-decoder.onnx"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-fp16/joiner.fp16.onnx", "asr-joiner.onnx"),
    ("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-fp16/tokens.txt", "asr-tokens.txt"),
];

const ITEMS: [Item; 3] = [
    Item {
        label: "Speaker segmentation model",
        url: "speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2",
        sha256: "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488",
        extract: &[("sherpa-onnx-pyannote-segmentation-3-0/model.int8.onnx", "segmentation.onnx")],
        single_name: "",
    },
    Item {
        label: "Speaker embedding model",
        url: "speaker-recongition-models/nemo_en_titanet_small.onnx",
        sha256: "ad4a1802485d8b34c722d2a9d04249662f2ece5d28a7a039063ca22f515a789e",
        extract: &[],
        single_name: "speaker-embedding.onnx",
    },
    Item {
        label: ASR_LABEL,
        url: ASR_URL,
        sha256: ASR_SHA,
        extract: &ASR_EXTRACT,
        single_name: "",
    },
];

/// Models live next to the program, so removing the install folder removes everything.
pub fn dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    exe.parent().unwrap_or(std::path::Path::new(".")).join("models")
}

pub struct Paths {
    pub seg: PathBuf,
    pub emb: PathBuf,
    pub enc: PathBuf,
    pub dec: PathBuf,
    pub joi: PathBuf,
    pub tok: PathBuf,
}

pub fn paths() -> Paths {
    let d = dir();
    Paths {
        seg: d.join("segmentation.onnx"),
        emb: d.join("speaker-embedding.onnx"),
        enc: d.join("asr-encoder.onnx"),
        dec: d.join("asr-decoder.onnx"),
        joi: d.join("asr-joiner.onnx"),
        tok: d.join("asr-tokens.txt"),
    }
}

pub fn ready() -> bool {
    let p = paths();
    let files = [&p.seg, &p.emb, &p.enc, &p.dec, &p.joi, &p.tok].iter().all(|f| f.is_file());
    #[cfg(feature = "gpu")]
    {
        return files && crate::gpu::libs_present();
    }
    #[cfg(not(feature = "gpu"))]
    files
}

/// Download and verify every model. `progress(label, fraction 0..1 overall)`.
pub fn download(progress: &dyn Fn(&str, f32)) -> Result<()> {
    let d = dir();
    fs::create_dir_all(&d)?;
    let n = ITEMS.len() as f32;
    for (i, it) in ITEMS.iter().enumerate() {
        let wanted: Vec<&str> = if it.extract.is_empty() { vec![it.single_name] } else { it.extract.iter().map(|e| e.1).collect() };
        if wanted.iter().all(|w| d.join(w).is_file()) {
            continue;
        }
        let url = format!("{BASE}/{}", it.url);
        let tmp = d.join(format!("download-{i}.part"));
        let resp = ureq::get(&url).call().map_err(|e| anyhow!("download failed ({url}): {e}"))?;
        let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut reader = resp.into_reader();
        let mut out = File::create(&tmp)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        let mut got: u64 = 0;
        loop {
            let k = reader.read(&mut buf).map_err(|e| anyhow!("download interrupted: {e}"))?;
            if k == 0 {
                break;
            }
            out.write_all(&buf[..k])?;
            hasher.update(&buf[..k]);
            got += k as u64;
            let frac = if total > 0 { got as f32 / total as f32 } else { 0.0 };
            progress(&format!("Downloading {} ({} / {} MB)", it.label, got / 1_000_000, total / 1_000_000), (i as f32 + frac) / n);
        }
        out.flush()?;
        drop(out);
        let sum: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum != it.sha256 {
            let _ = fs::remove_file(&tmp);
            bail!("checksum mismatch for {} (download corrupted), please retry", it.label);
        }
        progress(&format!("Unpacking {}", it.label), (i as f32 + 1.0) / n);
        if it.extract.is_empty() {
            fs::rename(&tmp, d.join(it.single_name))?;
        } else {
            let mut ar = tar::Archive::new(bzip2::read::BzDecoder::new(File::open(&tmp)?));
            let mut found = 0;
            for entry in ar.entries()? {
                let mut e = entry?;
                let path = e.path()?.to_string_lossy().replace('\\', "/");
                if let Some((_, name)) = it.extract.iter().find(|(p, _)| *p == path) {
                    let part = d.join(format!("{name}.part"));
                    e.unpack(&part)?;
                    fs::rename(&part, d.join(name))?;
                    found += 1;
                }
            }
            let _ = fs::remove_file(&tmp);
            if found != it.extract.len() {
                bail!("model archive for {} was missing files", it.label);
            }
        }
    }
    #[cfg(feature = "gpu")]
    crate::gpu::ensure(progress)?;
    progress("Models ready", 1.0);
    Ok(())
}
