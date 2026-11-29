use std::path::PathBuf;
use twoscribe::{engine, models, to_srt, to_text};

fn main() {
    let mut file: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut speakers = 0; // 0 = detect automatically
    let mut threads = engine::default_threads();
    let mut srt = false;
    let mut download_only = false;
    let mut check = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" | "--output" => out = args.next().map(PathBuf::from),
            "--speakers" => speakers = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--threads" => threads = args.next().and_then(|v| v.parse().ok()).unwrap_or(threads),
            "--srt" => srt = true,
            "--download-models" => download_only = true,
            "--check" => check = true,
            "-h" | "--help" => {
                eprintln!("twoscribe-cli <audio-or-video-file> [-o out.txt] [--srt] [--speakers N (default: auto-detect)] [--threads N]\ntwoscribe-cli --download-models");
                return;
            }
            _ => file = Some(PathBuf::from(a)),
        }
    }
    let prog = |label: &str, f: f32| eprint!("\r\x1b[K{} {:>3.0}%", label, f * 100.0);
    if !models::ready() {
        if let Err(e) = models::download(&prog) {
            eprintln!("\nerror: {e}");
            std::process::exit(1);
        }
        eprintln!();
    }
    if check {
        #[cfg(feature = "gpu")]
        match twoscribe::gpu::activate() {
            Ok(p) => {
                println!("provider: {p}");
                println!("{}", twoscribe::gpu::report());
            }
            Err(e) => {
                println!("gpu not usable: {e}");
                std::process::exit(3);
            }
        }
        #[cfg(not(feature = "gpu"))]
        println!("provider: cpu");
        return;
    }
    if download_only {
        return;
    }
    let Some(file) = file else {
        eprintln!("usage: twoscribe-cli <file> [-o out.txt] [--srt]");
        std::process::exit(2);
    };
    match engine::run(&file, speakers, threads, &prog) {
        Ok(turns) => {
            eprintln!();
            let n = turns.iter().map(|t| t.speaker).max().unwrap_or(0);
            eprintln!("speakers found: {n}");
            let s = if srt { to_srt(&turns) } else { to_text(&turns) };
            match out {
                Some(o) => std::fs::write(o, s).expect("write failed"),
                None => print!("{s}"),
            }
        }
        Err(e) => {
            eprintln!("\nerror: {e}");
            std::process::exit(1);
        }
    }
}
