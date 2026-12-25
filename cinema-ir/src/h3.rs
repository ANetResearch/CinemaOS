//! H3 prompt compiler: H3PromptSchema JSON -> six-section document.

use serde_json::Value;

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

fn text_or_list(v: Option<&Value>, sep: &str) -> String {
    match v {
        Some(Value::String(x)) => x.trim().to_string(),
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str()).map(|x| x.trim().trim_end_matches(['.', ';', ','])).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(sep),
        _ => String::new(),
    }
}

/// A sentence with exactly one terminal mark.
fn sent(x: &str) -> String {
    let t = x.trim().trim_end_matches(|c: char| c == ';' || c == ',' || c.is_whitespace());
    if t.is_empty() {
        return String::new();
    }
    let t = t.trim_end_matches("..");
    match t.chars().last() {
        Some('.' | '!' | '?' | '"' | '”' | '。' | '！' | '？' | ')' ) => t.to_string(),
        _ => format!("{t}."),
    }
}

/// Lower-case the first letter when a fragment continues a sentence ("The x" -> "the x").
fn cap(x: &str) -> String {
    let mut c = x.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn cont(x: &str) -> String {
    let t = x.trim();
    let mut c = t.chars();
    match (c.next(), c.next()) {
        (Some(a), Some(b)) if a.is_ascii_uppercase() && b.is_ascii_lowercase() => {
            let mut o = a.to_ascii_lowercase().to_string();
            o.push_str(&t[1..]);
            o
        }
        _ => t.to_string(),
    }
}

fn strip_label<'a>(x: &'a str, label: &str) -> &'a str {
    let t = x.trim();
    // `get` declines a cut inside a multi-byte character (such text cannot start with the label).
    match t.get(..label.len()) {
        Some(head) if head.eq_ignore_ascii_case(label) => t[label.len()..].trim_start_matches([':', ' ']),
        _ => t,
    }
}

/// Render the H3 six-section prompt document from an H3PromptSchema object.
pub fn render(o: &Value) -> Result<String, String> {
    let mut out = String::new();
    out.push_str("subject_definitions:\n");
    let subjects = o.get("subject_definitions").and_then(Value::as_array).ok_or("subject_definitions missing")?;
    for (i, sd) in subjects.iter().enumerate() {
        let n = i + 1;
        let slot = s(sd, "reference_slot");
        let slot = if slot.is_empty() { format!("<Picture {n}>") } else { slot.to_string() };
        let mut line = format!("<Subject {n}> is {} from {}, serving as {}.", cont(s(sd, "name")), slot, cont(s(sd, "role")).trim_end_matches('.'));
        let d = sent(s(sd, "description"));
        if !d.is_empty() {
            line.push(' ');
            line.push_str(&d);
        }
        let locks: Vec<String> = match sd.get("locks") {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
            Some(Value::String(x)) => vec![x.clone()],
            _ => vec![],
        };
        for l in locks {
            let l = l.trim();
            if l.is_empty() {
                continue;
            }
            let l = strip_label(l, "Lock");
            let lower = l.to_lowercase();
            let text = if lower.starts_with("blocking lock") || lower.starts_with("costume lock") { l.to_string() } else { format!("Lock: {l}") };
            line.push(' ');
            line.push_str(&sent(&text));
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out.push_str("\nsummary:\n");
    out.push_str(s(o, "summary"));
    out.push_str("\n\nretention_analysis:\n");
    if let Some(ra) = o.get("retention_analysis").and_then(Value::as_array) {
        for (i, r) in ra.iter().enumerate() {
            let status = if s(r, "status").is_empty() { "fully_preserved" } else { s(r, "status") };
            let app = if s(r, "appearance").is_empty() { "appears in this shot" } else { s(r, "appearance") };
            out.push_str(&format!("<Subject {}> ({}): {} — {}\n", i + 1, app, status, sent(s(r, "retained"))));
        }
    }
    out.push_str("\ndetailed_description:\n");
    let dd = o.get("detailed_description").ok_or("detailed_description missing")?;
    let dur = dd.get("duration_sec").and_then(Value::as_f64).unwrap_or(0.0);
    let fps = dd.get("fps").and_then(Value::as_f64).unwrap_or(24.0);
    let orient = match s(dd, "aspect_ratio") {
        "9:16" | "3:4" | "2:3" => "vertical",
        "1:1" => "square",
        _ => "horizontal",
    };
    let look = s(dd, "look");
    if look.contains("single clip") {
        out.push_str(&sent(look));
    } else {
        out.push_str(&format!("{} {}, single clip {:.1}s, {}fps, {}", s(dd, "aspect_ratio"), orient, dur, fps as u32, sent(&cont(look))));
    }
    out.push('\n');
    let shots = dd.get("shots").and_then(Value::as_array).ok_or("shots missing")?;
    for (i, sh) in shots.iter().enumerate() {
        let start = sh.get("start_sec").and_then(Value::as_f64).unwrap_or(0.0);
        let lead = if i == 0 { format!("[Shot {}] At {:.1}s, ", i + 1, start) } else { format!("[Shot {}] At {:.1}s, cut to ", i + 1, start) };
        let mut p = format!("{lead}{}, {}", cont(s(sh, "shot_size")), sent(&cont(s(sh, "camera"))));
        let pacing = strip_label(s(sh, "pacing"), "pacing");
        if !pacing.is_empty() {
            p.push_str(&format!(" pacing: {}", sent(&cont(pacing))));
        }
        let b = sent(s(sh, "blocking"));
        if !b.is_empty() {
            p.push(' ');
            p.push_str(&b);
        }
        for (label, key) in [("Start", "start"), ("Middle", "middle"), ("End", "end"), ("Mood", "mood"), ("Blur", "blur")] {
            let v = strip_label(s(sh, key), label);
            if !v.is_empty() {
                p.push_str(&format!(" {label}: {}", sent(v)));
            }
        }
        let lines = sh.get("dialogue").and_then(Value::as_array).cloned().unwrap_or_default();
        for d in &lines {
            let voice = s(d, "voice");
            // The speaker opens a new sentence after the preceding full stop.
            let who = cap(&if voice.is_empty() { s(d, "speaker").to_string() } else { format!("{} ({})", s(d, "speaker"), voice) });
            p.push_str(&format!(" {who} says, <d>[Chinese] {}</d>;", s(d, "line")));
            let ar = s(d, "audio_ref");
            if !ar.is_empty() {
                p.push_str(&format!(" the voice follows {ar};"));
            }
        }
        if i + 1 == shots.len() {
            let fl = s(dd, "final_line");
            if !fl.is_empty() {
                p.push(' ');
                p.push_str(&sent(fl));
            } else if lines.is_empty() {
                p.push_str(" No character speaks any line in this shot; any human voices are indistinct walla only.");
            }
            if !fl.contains("Hold the last frame") {
                p.push_str(" Hold the last frame.");
            }
        } else if lines.is_empty() {
            p.push_str(" No character speaks any line in this shot.");
        }
        out.push_str(p.trim());
        out.push('\n');
    }
    out.push_str("\noverall_soundscape:\n");
    out.push_str(&sent(&text_or_list(o.get("overall_soundscape"), ", ")));
    out.push_str("\n\nnon_diegetic_music:\n");
    let m = match o.get("non_diegetic_music") {
        Some(Value::String(x)) if !x.is_empty() => x.clone(),
        Some(Value::Object(m)) if m.get("enabled").and_then(Value::as_bool) == Some(true) => {
            m.get("description").and_then(Value::as_str).unwrap_or("").to_string()
        }
        _ => "N/A".to_string(),
    };
    out.push_str(&m);
    out.push('\n');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_are_stripped_and_multibyte_text_is_left_alone() {
        assert_eq!(strip_label("Pacing: natural speed", "pacing"), "natural speed");
        assert_eq!(strip_label("pacing natural speed", "pacing"), "natural speed");
        // A cut at the label's length would fall inside a character here.
        assert_eq!(strip_label("中景视角，缓慢推进", "pacing"), "中景视角，缓慢推进");
        assert_eq!(strip_label("Lo", "Lock"), "Lo");
    }

    #[test]
    fn render_clean() {
        let v = serde_json::json!({
            "subject_definitions": [{"reference_slot": "<Picture 1>", "name": "The old tuner", "role": "the father", "description": "Male, 76, white hair", "locks": ["Costume lock for this shot: grey gown."]}],
            "summary": "A short scene.",
            "retention_analysis": [{"status": "fully_preserved", "retained": "face and gown are retained."}],
            "detailed_description": {"aspect_ratio": "16:9", "duration_sec": 5, "fps": 24, "look": "Hand-drawn noir; no on-screen text.", "final_line": "",
              "shots": [{"start_sec": 0.0, "shot_size": "Medium close-up", "camera": "Locked-off tripod, one slow push in", "pacing": "pacing: natural speed", "blocking": "He sits at centre", "start": "Start: he lifts his hand", "middle": "he waits", "end": "he smiles", "mood": "tender", "blur": "background soft", "dialogue": []}]},
            "overall_soundscape": ["room tone", "rain on glass", "raw production location sound only, no background music."],
            "non_diegetic_music": "N/A"
        });
        let t = render(&v).unwrap();
        assert!(t.contains("<Subject 1> is the old tuner from <Picture 1>, serving as the father. Male, 76, white hair. Costume lock for this shot: grey gown.\n"));
        assert!(t.contains("16:9 horizontal, single clip 5.0s, 24fps, hand-drawn noir; no on-screen text.\n"));
        assert!(t.contains("[Shot 1] At 0.0s, medium close-up, locked-off tripod, one slow push in. pacing: natural speed. He sits at centre. Start: he lifts his hand."));
        assert!(!t.contains(".."));
        assert!(t.contains("Hold the last frame."));
    }
}
