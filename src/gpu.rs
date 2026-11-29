//! GPU (NVIDIA CUDA) support. The CUDA 11.8 runtime libraries that the GPU build of
//! onnxruntime needs are used from this PC when present, otherwise they are downloaded
//! from NVIDIA into the install folder (and removed again on uninstall).
use anyhow::{anyhow, bail, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

struct Pack {
    provides: &'static [&'static str],
    label: &'static str,
    url: &'static str,
    sha256: &'static str,
}

const PACKS: [Pack; 4] = [
    Pack {
        provides: &["cudart64_110.dll"],
        label: "NVIDIA CUDA runtime 11.8",
        url: "https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/windows-x86_64/cuda_cudart-windows-x86_64-11.8.89-archive.zip",
        sha256: "988cc9e7d3785d4b1975521f312c57c6814cbf15e73a2b7941d961835f2a945e",
    },
    Pack {
        provides: &["cublas64_11.dll", "cublasLt64_11.dll"],
        label: "NVIDIA cuBLAS 11.8",
        url: "https://developer.download.nvidia.com/compute/cuda/redist/libcublas/windows-x86_64/libcublas-windows-x86_64-11.11.3.6-archive.zip",
        sha256: "67b0934a6359e4ee26fff823c356021589d392c4fd49ca12624f570edc08e2b9",
    },
    Pack {
        provides: &["cufft64_10.dll"],
        label: "NVIDIA cuFFT 11.8",
        url: "https://developer.download.nvidia.com/compute/cuda/redist/libcufft/windows-x86_64/libcufft-windows-x86_64-10.9.0.58-archive.zip",
        sha256: "a4071a85e3983bf42ea7a2e9bebe3b0b3c9ac258668580adc32ee1c385f7556f",
    },
    Pack {
        provides: &["cudnn64_8.dll", "cudnn_ops_infer64_8.dll", "cudnn_cnn_infer64_8.dll"],
        label: "NVIDIA cuDNN 8.9 for CUDA 11",
        url: "https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/windows-x86_64/cudnn-windows-x86_64-8.9.7.29_cuda11-archive.zip",
        sha256: "5e45478efe71a96329e6c0d2a3a2f79c747c15b2a51fead4b84c89b02cbf1671",
    },
];

const NEEDED: [&str; 7] = [
    "cudart64_110.dll",
    "cublas64_11.dll",
    "cublasLt64_11.dll",
    "cufft64_10.dll",
    "cudnn64_8.dll",
    "cudnn_ops_infer64_8.dll",
    "cudnn_cnn_infer64_8.dll",
];

pub fn app_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    exe.parent().unwrap_or(Path::new(".")).to_path_buf()
}

/// Folders on this PC where CUDA 11 / cuDNN 8 libraries may already live (toolkit installs,
/// PATH, PyTorch / onnxruntime pip packages). Existing copies are reused instead of downloading.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![app_dir()];
    if let Some(p) = std::env::var_os("PATH") {
        v.extend(std::env::split_paths(&p));
    }
    for (k, val) in std::env::vars_os() {
        if k.to_string_lossy().to_uppercase().starts_with("CUDA_PATH") {
            v.push(PathBuf::from(&val).join("bin"));
        }
    }
    let kids = |d: PathBuf| -> Vec<PathBuf> {
        fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default()
    };
    for pf in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(pf) {
            let pf = PathBuf::from(pf);
            for d in kids(pf.join("NVIDIA GPU Computing Toolkit").join("CUDA")) {
                v.push(d.join("bin"));
            }
            for d in kids(pf.join("NVIDIA").join("CUDNN")) {
                v.push(d.join("bin"));
                for e in kids(d.join("bin")) {
                    v.push(e);
                }
            }
        }
    }
    if let Some(la) = std::env::var_os("LOCALAPPDATA") {
        for d in kids(PathBuf::from(la).join("Programs").join("Python")) {
            let sp = d.join("Lib").join("site-packages");
            v.push(sp.join("torch").join("lib"));
            v.push(sp.join("onnxruntime").join("capi"));
        }
    }
    v.retain(|d| d.is_dir());
    v
}

/// Where each needed library was found on this PC (None = missing).
fn resolve() -> Vec<(&'static str, Option<PathBuf>)> {
    let dirs = candidate_dirs();
    NEEDED
        .iter()
        .map(|n| (*n, dirs.iter().map(|d| d.join(n)).find(|p| p.is_file())))
        .collect()
}

pub fn missing_libs() -> Vec<&'static str> {
    resolve().into_iter().filter(|(_, p)| p.is_none()).map(|(n, _)| n).collect()
}

pub fn libs_present() -> bool {
    missing_libs().is_empty()
}

/// Human-readable list of which libraries are reused from where.
pub fn report() -> String {
    let app = app_dir();
    resolve()
        .into_iter()
        .map(|(n, p)| match p {
            Some(p) if p.parent() == Some(app.as_path()) => format!("  {n}: in install folder"),
            Some(p) => format!("  {n}: reused from {}", p.display()),
            None => format!("  {n}: MISSING"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(windows)]
fn load(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut core::ffi::c_void, flags: u32) -> *mut core::ffi::c_void;
    }
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // 0x8 = LOAD_WITH_ALTERED_SEARCH_PATH: dependencies are looked up next to the library
    unsafe { !LoadLibraryExW(w.as_ptr(), std::ptr::null_mut(), 0x8).is_null() }
}

#[cfg(not(windows))]
fn load(_p: &Path) -> bool {
    false
}

/// Load the NVIDIA libraries from wherever they were found (so onnxruntime reuses them),
/// then check that the CUDA provider can load. Returns the onnxruntime provider name.
/// `TWOSCRIBE_PROVIDER=cpu` forces CPU (only meant for testing).
pub fn activate() -> Result<String> {
    if std::env::var("TWOSCRIBE_PROVIDER").map(|v| v == "cpu").unwrap_or(false) {
        return Ok("cpu".into());
    }
    let found = resolve();
    let miss: Vec<&str> = found.iter().filter(|(_, p)| p.is_none()).map(|(n, _)| *n).collect();
    if !miss.is_empty() {
        bail!("NVIDIA CUDA libraries are missing ({}). Start TwoScribe again to download them.", miss.join(", "));
    }
    let mut paths: Vec<PathBuf> = vec![app_dir()];
    for (_, p) in &found {
        if let Some(d) = p.as_ref().and_then(|p| p.parent()) {
            if !paths.iter().any(|x| x == d) {
                paths.push(d.to_path_buf());
            }
        }
    }
    if let Some(p) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&p));
    }
    if let Ok(joined) = std::env::join_paths(paths) {
        std::env::set_var("PATH", joined);
    }
    // dependency order: runtime, cuBLAS, cuFFT, cuDNN
    for name in ["cudart64_110.dll", "cublasLt64_11.dll", "cublas64_11.dll", "cufft64_10.dll", "cudnn_ops_infer64_8.dll", "cudnn_cnn_infer64_8.dll", "cudnn64_8.dll"] {
        if let Some((_, Some(p))) = found.iter().find(|(n, _)| *n == name) {
            if !load(p) {
                bail!("Could not load {} ({}). It may be a different version or damaged; delete it or install the matching CUDA 11.8 / cuDNN 8 files.", name, p.display());
            }
        }
    }
    let prov = app_dir().join("onnxruntime_providers_cuda.dll");
    if !prov.is_file() {
        bail!("onnxruntime_providers_cuda.dll is missing from the install folder; reinstall TwoScribe GPU.");
    }
    if !load(&prov) {
        bail!("The NVIDIA GPU runtime could not be loaded. Check that an NVIDIA driver is installed (open a command prompt and run nvidia-smi) and that the GPU is an NVIDIA card.");
    }
    Ok("cuda".into())
}

/// Download any missing CUDA libraries into the install folder.
pub fn ensure(progress: &dyn Fn(&str, f32)) -> Result<()> {
    if libs_present() {
        return Ok(());
    }
    let dir = app_dir();
    let missing = missing_libs();
    let n = PACKS.len() as f32;
    for (i, pk) in PACKS.iter().enumerate() {
        if !pk.provides.iter().any(|p| missing.contains(p)) {
            continue; // this part is already on the PC, reuse it
        }
        let tmp = dir.join(format!("cuda-download-{i}.part"));
        let resp = ureq::get(pk.url).call().map_err(|e| anyhow!("download failed ({}): {e}", pk.url))?;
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
            progress(&format!("Downloading {} ({} / {} MB)", pk.label, got / 1_000_000, total / 1_000_000), (i as f32 + frac) / n);
        }
        out.flush()?;
        drop(out);
        let sum: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum != pk.sha256 {
            let _ = fs::remove_file(&tmp);
            bail!("checksum mismatch for {} (download corrupted), please retry", pk.label);
        }
        progress(&format!("Unpacking {}", pk.label), (i as f32 + 1.0) / n);
        let mut zip = zip::ZipArchive::new(File::open(&tmp)?)?;
        for k in 0..zip.len() {
            let mut f = zip.by_index(k)?;
            let name = f.name().replace('\\', "/");
            let base = name.rsplit('/').next().unwrap_or("").to_string();
            // keep only the libraries that are missing: nothing else is stored
            if f.is_file() && name.contains("/bin/") && pk.provides.contains(&base.as_str()) && missing.contains(&base.as_str()) {
                let part = dir.join(format!("{base}.part"));
                let mut o = File::create(&part)?;
                std::io::copy(&mut f, &mut o)?;
                drop(o);
                fs::rename(&part, dir.join(&base))?;
            }
        }
        let _ = fs::remove_file(&tmp);
    }
    let miss = missing_libs();
    if !miss.is_empty() {
        bail!("CUDA download finished but these files are still missing: {}", miss.join(", "));
    }
    Ok(())
}
