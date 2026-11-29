pub mod audio;
pub mod engine;
pub mod models;
#[cfg(feature = "gpu")]
pub mod gpu;

#[derive(Clone, Debug)]
pub struct Turn {
    pub speaker: usize, // 1-based
    pub start: f32,
    pub end: f32,
    pub text: String,
}

fn hms(t: f32, sep: char) -> String {
    let ms = (t * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, sep, ms % 1000)
}

pub fn to_text(turns: &[Turn]) -> String {
    let mut s = String::new();
    for t in turns {
        s.push_str(&format!("[{}] Speaker {}: {}\n\n", &hms(t.start, '.')[..8], t.speaker, t.text));
    }
    s
}

pub fn to_srt(turns: &[Turn]) -> String {
    let mut s = String::new();
    for (i, t) in turns.iter().enumerate() {
        s.push_str(&format!("{}\n{} --> {}\nSpeaker {}: {}\n\n", i + 1, hms(t.start, ','), hms(t.end, ','), t.speaker, t.text));
    }
    s
}
