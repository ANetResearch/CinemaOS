//! Cinema Validator: deterministic checks of Cinema-9B task outputs
//! (docs/topics/cinema-ir.rst). Rules that can be decided by a program are
//! decided here; creative and technical judgement is left to the model.

use crate::family::{frames_legal, FamilyDescriptor};
use crate::registry::Registry;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Default)]
pub struct Report {
    pub ok: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl Report {
    fn err(&mut self, m: impl Into<String>) {
        self.errors.push(m.into());
    }
    fn warn(&mut self, m: impl Into<String>) {
        self.warnings.push(m.into());
    }
    fn done(mut self) -> Self {
        self.ok = self.errors.is_empty();
        self
    }
}

pub const TASKS: [(&str, &str); 12] = [
    ("C01", "Prompt Engineering"),
    ("C02", "Screenwriting"),
    ("C03", "Storyboarding"),
    ("C04", "Visual Composition"),
    ("C05", "Blocking"),
    ("C06", "Cinematography"),
    ("C07", "Continuity"),
    ("C08", "Editorial Planning"),
    ("C09", "Audio Direction"),
    ("C10", "Director Review"),
    ("C11", "Model Composition"),
    ("C12", "Production Planning"),
];

pub const SHOT_SIZES: [&str; 9] = ["ELS", "LS", "FS", "MLS", "MS", "MCU", "CU", "BCU", "ECU"];
pub const REVIEW_DIMS: [&str; 9] = [
    "narrative", "pacing", "dialogue", "cinematography", "blocking", "continuity", "prompt_quality", "feasibility", "sound",
];

pub fn task_name(id: &str) -> &'static str {
    TASKS.iter().find(|(t, _)| *t == id).map(|(_, n)| *n).unwrap_or("Unknown")
}

fn arr<'a>(v: &'a Value, k: &str) -> Option<&'a Vec<Value>> {
    v.get(k).and_then(Value::as_array)
}
fn st<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}
fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64)
}
fn need_str(r: &mut Report, v: &Value, k: &str, ctx: &str) {
    match st(v, k) {
        Some(x) if !x.trim().is_empty() => {}
        _ => r.err(format!("{ctx}.{k} must be a non-empty string")),
    }
}
fn need_arr<'a>(r: &mut Report, v: &'a Value, k: &str, ctx: &str) -> &'a [Value] {
    match arr(v, k) {
        Some(a) if !a.is_empty() => a.as_slice(),
        _ => {
            r.err(format!("{ctx}.{k} must be a non-empty array"));
            &[]
        }
    }
}

fn cjk_ratio(s: &str) -> f64 {
    let total = s.chars().filter(|c| !c.is_whitespace()).count().max(1);
    let cjk = s.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count();
    cjk as f64 / total as f64
}

fn zh_chars(s: &str) -> usize {
    s.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).count()
}

/// Validate one task output. `input` is the task input object given to Cinema-9B.
pub fn validate(task: &str, input: &Value, output: &Value, reg: &Registry) -> Report {
    let mut r = Report::default();
    if !output.is_object() {
        r.err("output must be a JSON object");
        return r.done();
    }
    match task {
        "C01" => c01(&mut r, input, output, reg),
        "C02" => c02(&mut r, output),
        "C03" => c03(&mut r, input, output),
        "C04" => c04(&mut r, output),
        "C05" => c05(&mut r, input, output),
        "C06" => c06(&mut r, output),
        "C07" => c07(&mut r, output),
        "C08" => c08(&mut r, input, output),
        "C09" => c09(&mut r, input, output),
        "C10" => c10(&mut r, output),
        "C11" => c11(&mut r, input, output, reg),
        "C12" => c12(&mut r, input, output, reg),
        _ => r.err(format!("unknown task {task}")),
    }
    r.done()
}

// ---------------------------------------------------------------- C01

fn target_family<'a>(input: &Value, reg: &'a Registry) -> Option<(&'a FamilyDescriptor, String)> {
    let t = input.get("target")?;
    let fam = st(t, "family")?;
    let mode = st(t, "mode").unwrap_or("").to_string();
    reg.family(fam).map(|f| (f, mode))
}

fn c01(r: &mut Report, input: &Value, o: &Value, reg: &Registry) {
    let Some((fam, mode)) = target_family(input, reg) else {
        r.err("input.target.family is unknown to the registry");
        return;
    };
    let expect = if mode.is_empty() { fam.family.clone() } else { format!("{}/{}", fam.family, mode) };
    if st(o, "target_model") != Some(expect.as_str()) {
        r.err(format!("target_model must be \"{expect}\""));
    }
    if fam.is_structured_h3() {
        if st(o, "format") == Some("text") {
            c01_h3_text(r, input, o, fam);
        } else {
            c01_h3(r, input, o, fam);
        }
        return;
    }
    need_str(r, o, "prompt", "output");
    let prompt = st(o, "prompt").unwrap_or("");
    let neg = o.get("negative_prompt").and_then(Value::as_str).unwrap_or("");
    match fam.prompt_dialect.negative_prompt.as_deref() {
        Some("none") if !neg.trim().is_empty() => r.err("this family does not use a negative prompt; negative_prompt must be null"),
        Some("required") if neg.trim().is_empty() => r.err("this family requires a negative prompt"),
        _ => {}
    }
    let langs = fam.prompt_dialect.languages.get("visual");
    let en_only = match langs {
        Some(Value::String(x)) => x == "en",
        Some(Value::Array(a)) => a.len() == 1 && a[0] == "en",
        _ => false,
    };
    if en_only {
        // Quoted strings (text to render) may be in any language.
        let unquoted: String = prompt.split('"').step_by(2).collect();
        if cjk_ratio(&unquoted) > 0.05 {
            r.err("this family reads English prompts; write the prompt in English (quote any text to render)");
        }
    }
    if fam.prompt_dialect.style == "tags" && prompt.matches(',').count() < 4 {
        r.err("tag dialect: the prompt must be a comma-separated tag list");
    }
    if let Some(max) = fam.prompt_dialect.max_tokens {
        let approx = prompt.split_whitespace().count() + zh_chars(prompt);
        if approx as u32 > max * 2 {
            r.warn(format!("prompt is long for a {max}-token encoder"));
        }
    }
    if fam.modality == "audio" {
        let lyrics_needed = input.get("constraints").and_then(|c| c.get("vocals")).and_then(Value::as_bool) == Some(true);
        if lyrics_needed && st(o, "lyrics").map(|l| l.trim().is_empty()).unwrap_or(true) {
            r.err("vocals requested: lyrics must be provided");
        }
    }
}

fn c01_h3(r: &mut Report, input: &Value, o: &Value, fam: &FamilyDescriptor) {
    if let Err(e) = crate::h3::render(o) {
        r.err(format!("H3 render: {e}"));
    }
    let refs: Vec<&str> = arr(input, "references")
        .map(|a| a.iter().filter_map(|x| st(x, "slot")).collect())
        .unwrap_or_default();
    let pictures: Vec<&str> = refs.iter().copied().filter(|s| s.starts_with("<Picture")).collect();
    let subjects = need_arr(r, o, "subject_definitions", "output");
    let mut seen = HashSet::new();
    for (i, sd) in subjects.iter().enumerate() {
        let ctx = format!("subject_definitions[{i}]");
        for k in ["reference_slot", "name", "role", "description"] {
            need_str(r, sd, k, &ctx);
        }
        let slot = st(sd, "reference_slot").unwrap_or("");
        let want = format!("<Picture {}>", i + 1);
        if slot != want {
            r.err(format!("{ctx}: <Subject {}> must come from {want}, found {slot}", i + 1));
        }
        if !pictures.is_empty() && !pictures.contains(&slot) {
            r.err(format!("{ctx}: {slot} was not sent"));
        }
        let desc = st(sd, "description").unwrap_or("");
        if desc.contains("<Subject") || desc.contains("<Picture") || desc.contains("serving as") {
            r.err(format!("{ctx}.description must hold only the reference details; the renderer writes the \"<Subject N> is … from <Picture N>, serving as …\" lead"));
        }
        seen.insert(slot.to_string());
    }
    if !pictures.is_empty() && subjects.len() != pictures.len() {
        r.err(format!("one subject per picture: {} pictures sent, {} subjects defined", pictures.len(), subjects.len()));
    }
    need_str(r, o, "summary", "output");
    let ra = need_arr(r, o, "retention_analysis", "output");
    if !subjects.is_empty() && ra.len() != subjects.len() {
        r.err("retention_analysis must have one line per subject");
    }
    let Some(dd) = o.get("detailed_description") else {
        r.err("detailed_description missing");
        return;
    };
    need_str(r, dd, "look", "detailed_description");
    let look = st(dd, "look").unwrap_or("");
    if look.contains("single clip") || look.contains("fps") || look.starts_with(st(dd, "aspect_ratio").unwrap_or("\u{0}")) {
        r.err("detailed_description.look must describe the look only; the renderer writes aspect ratio, duration and frame rate");
    }
    let ar = st(dd, "aspect_ratio").unwrap_or("");
    if !fam.canvas.aspect_ratios.iter().any(|a| a == ar) {
        r.err(format!("aspect_ratio {ar} is not supported by {}", fam.family));
    }
    let dur = num(dd, "duration_sec").unwrap_or(0.0);
    if let Some(d) = &fam.canvas.duration_sec {
        if dur < d.min || dur > d.max {
            r.err(format!("duration_sec {dur} outside {}–{} s", d.min, d.max));
        }
    }
    if let Some(want) = input.get("constraints").and_then(|c| num(c, "duration_sec")) {
        if (want - dur).abs() > 0.05 {
            r.err(format!("duration_sec must equal the requested {want}"));
        }
    }
    if num(dd, "fps") != fam.canvas.fps {
        r.err(format!("fps must be {:?}", fam.canvas.fps));
    }
    let shots = need_arr(r, dd, "shots", "detailed_description");
    let mut last = -1.0;
    let mut spoken: Vec<String> = Vec::new();
    for (i, sh) in shots.iter().enumerate() {
        let ctx = format!("shots[{i}]");
        for k in ["shot_size", "camera", "pacing", "start", "middle", "end", "mood", "blur"] {
            need_str(r, sh, k, &ctx);
        }
        let t = num(sh, "start_sec").unwrap_or(-1.0);
        if i == 0 && t != 0.0 {
            r.err("the first shot starts at 0.0 s");
        }
        if t <= last && i > 0 {
            r.err(format!("{ctx}: start times must strictly increase"));
        }
        if t >= dur && dur > 0.0 {
            r.err(format!("{ctx}: start {t} s is not below the clip duration"));
        }
        last = t;
        if let Some(lines) = arr(sh, "dialogue") {
            for d in lines {
                need_str(r, d, "speaker", &ctx);
                need_str(r, d, "line", &ctx);
                if let Some(l) = st(d, "line") {
                    spoken.push(l.to_string());
                }
            }
        }
    }
    // Dialogue must be verbatim: every requested line exactly once.
    if let Some(req) = arr(input, "dialogue") {
        let mut count: HashMap<&str, usize> = HashMap::new();
        for l in &spoken {
            *count.entry(l.as_str()).or_default() += 1;
        }
        for d in req {
            if let Some(line) = st(d, "line") {
                match count.get(line) {
                    Some(1) => {}
                    Some(n) => r.err(format!("line \"{line}\" spoken {n} times; each line once")),
                    None => r.err(format!("requested line \"{line}\" missing or not verbatim")),
                }
            }
        }
        if spoken.len() > req.len() {
            r.err("output adds dialogue that was not requested");
        }
    }
    let total_zh: usize = spoken.iter().map(|l| zh_chars(l)).sum();
    if dur > 0.0 && total_zh as f64 / dur > 4.5 {
        r.warn(format!("speaking rate {:.1} characters/s exceeds about 4", total_zh as f64 / dur));
    }
    let music_wanted = input.get("constraints").and_then(|c| c.get("score_in_clip")).and_then(Value::as_bool) == Some(true);
    let m = o.get("non_diegetic_music");
    let is_na = matches!(m, Some(Value::String(x)) if x == "N/A")
        || matches!(m, Some(Value::Object(x)) if x.get("enabled").and_then(Value::as_bool) == Some(false));
    if !music_wanted && !is_na {
        r.err("non_diegetic_music must be N/A unless the request asks for score inside the clip");
    }
    match o.get("overall_soundscape") {
        Some(Value::Array(a)) if !a.is_empty() => {}
        Some(Value::String(x)) if !x.trim().is_empty() => {}
        _ => r.err("overall_soundscape must list concrete diegetic sound sources"),
    }
    let _ = seen;
}

/// The six sections of an H3 prompt document, in order.
pub const H3_SECTIONS: [&str; 6] = ["subject_definitions", "summary", "retention_analysis", "detailed_description", "overall_soundscape", "non_diegetic_music"];

/// Byte offsets of the section headers (`name:` at the start of a line), in document order.
pub fn h3_text_sections(p: &str) -> Vec<(usize, usize, &'static str)> {
    let mut out = vec![];
    let mut off = 0;
    for line in p.split_inclusive('\n') {
        let t = line.trim_start();
        for s in H3_SECTIONS {
            if let Some(rest) = t.strip_prefix(s) {
                if rest.trim_start().starts_with(':') {
                    let colon = off + (line.len() - t.len()) + s.len() + rest.find(':').unwrap_or(0) + 1;
                    out.push((off, colon, s));
                }
            }
        }
        off += line.len();
    }
    out
}

/// Numbers N of every `<Tag N>` in `p`.
fn tag_numbers(p: &str, tag: &str) -> Vec<u32> {
    let pat = format!("<{tag} ");
    p.match_indices(&pat)
        .filter_map(|(i, _)| {
            let rest = &p[i + pat.len()..];
            let end = rest.find('>')?;
            rest[..end].trim().parse().ok()
        })
        .collect()
}

/// Shot numbers and start times (`[Shot k] At mm:ss.mmm` or `At x.x s`; shot 1 may omit the time).
fn h3_text_shots(dd: &str) -> Vec<(u32, Option<f64>)> {
    let mut out = vec![];
    for (i, _) in dd.match_indices("[Shot ") {
        // Only a shot header at the start of a line opens a shot; mentions inside text do not.
        let line_start = dd[..i].rfind('\n').map(|n| n + 1).unwrap_or(0);
        if !dd[line_start..i].trim().is_empty() {
            continue;
        }
        let rest = &dd[i + 6..];
        let Some(end) = rest.find(']') else { continue };
        let Ok(k) = rest[..end].trim().parse::<u32>() else { continue };
        let after = rest[end + 1..].trim_start();
        let t = after.strip_prefix("At").map(str::trim_start).and_then(|a| {
            let num: String = a.chars().take_while(|c| c.is_ascii_digit() || *c == ':' || *c == '.').collect();
            let num = num.trim_end_matches('.');
            match num.split_once(':') {
                Some((m, s)) => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
                None => num.parse::<f64>().ok(),
            }
        });
        out.push((k, t));
    }
    out
}

/// Spoken lines inside `<d>…</d>`, without a leading `[Language]` tag.
pub fn h3_text_lines(p: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = p;
    while let Some(a) = rest.find("<d>") {
        let tail = &rest[a + 3..];
        let Some(b) = tail.find("</d>") else { break };
        let mut l = tail[..b].trim();
        if l.starts_with('[') {
            if let Some(e) = l.find(']') {
                l = l[e + 1..].trim();
            }
        }
        out.push(l.to_string());
        rest = &tail[b + 4..];
    }
    out
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Estimated speaking time in seconds: about 4 Chinese characters or 2.7 English words per second.
pub fn speech_seconds(lines: &[String]) -> f64 {
    lines
        .iter()
        .map(|l| zh_chars(l) as f64 / 4.0 + l.split(|c: char| !(c.is_ascii_alphabetic() || c == '\'')).filter(|w| !w.is_empty()).count() as f64 / 2.7)
        .sum()
}

/// C01 for H3 with `"format": "text"`: the output carries the final six-section document in `prompt`.
fn c01_h3_text(r: &mut Report, input: &Value, o: &Value, fam: &FamilyDescriptor) {
    need_str(r, o, "prompt", "output");
    let p = st(o, "prompt").unwrap_or("");
    let secs = h3_text_sections(p);
    let names: Vec<&str> = secs.iter().map(|s| s.2).collect();
    for s in H3_SECTIONS {
        match names.iter().filter(|n| **n == s).count() {
            0 => r.err(format!("section {s}: is missing")),
            1 => {}
            _ => r.err(format!("section {s}: appears more than once")),
        }
    }
    if names.len() == H3_SECTIONS.len() && names != H3_SECTIONS {
        r.err(format!("sections must follow the order {}", H3_SECTIONS.join(", ")));
    }
    if !p.trim_start().starts_with("subject_definitions") {
        r.err("the document must begin with subject_definitions:");
    }
    let body = |name: &str| -> &str {
        let Some(i) = secs.iter().position(|s| s.2 == name) else { return "" };
        let end = secs.get(i + 1).map(|s| s.0).unwrap_or(p.len());
        p[secs[i].1..end].trim()
    };
    let slots: Vec<&str> = arr(input, "references").map(|a| a.iter().filter_map(|x| st(x, "slot")).collect()).unwrap_or_default();
    let n_pic = slots.iter().filter(|s| s.starts_with("<Picture")).count() as u32;
    let n_aud = slots.iter().filter(|s| s.starts_with("<Audio")).count() as u32;
    let pics = tag_numbers(p, "Picture");
    if let Some(&m) = pics.iter().max() {
        if m > n_pic {
            r.err(format!("<Picture {m}> was not sent ({n_pic} pictures in the request)"));
        }
    }
    if let Some(&m) = tag_numbers(p, "Audio").iter().max() {
        if m > n_aud {
            r.err(format!("<Audio {m}> was not sent ({n_aud} audio references in the request)"));
        }
    }
    let defined = tag_numbers(body("subject_definitions"), "Subject");
    if defined.is_empty() {
        r.err("subject_definitions must define at least one <Subject N>");
    }
    let mut d = defined.clone();
    d.sort_unstable();
    d.dedup();
    if d.first() != Some(&1) || d.windows(2).any(|w| w[1] != w[0] + 1) {
        r.err("subjects must be numbered <Subject 1>, <Subject 2>, … without gaps");
    }
    if let Some(&m) = tag_numbers(p, "Subject").iter().max() {
        if Some(&m) > d.last() {
            r.err(format!("<Subject {m}> is used but not defined"));
        }
    }
    if body("summary").is_empty() {
        r.err("summary is empty");
    }
    let dur = input.get("constraints").and_then(|c| num(c, "duration_sec")).unwrap_or(0.0);
    if let Some(dd) = &fam.canvas.duration_sec {
        if dur > 0.0 && (dur < dd.min || dur > dd.max) {
            r.err(format!("duration {dur} s outside {}–{} s", dd.min, dd.max));
        }
    }
    let shots = h3_text_shots(body("detailed_description"));
    if shots.is_empty() {
        r.err("detailed_description must contain [Shot 1] …");
    }
    let mut last = -1.0;
    for (i, (k, t)) in shots.iter().enumerate() {
        if *k != i as u32 + 1 {
            r.err(format!("shots must be numbered in order; found [Shot {k}] at position {}", i + 1));
            break;
        }
        let t = match (i, t) {
            (0, None) => 0.0,
            (0, Some(x)) if *x != 0.0 => {
                r.err("the first shot starts at 0.0 s");
                *x
            }
            (_, Some(x)) => *x,
            (_, None) => {
                r.err(format!("[Shot {k}] has no start time (At mm:ss.mmm)"));
                break;
            }
        };
        if i > 0 && t <= last {
            r.err(format!("[Shot {k}]: start times must strictly increase"));
        }
        if dur > 0.0 && t >= dur {
            r.err(format!("[Shot {k}]: start {t} s is not below the clip duration {dur} s"));
        }
        last = t;
    }
    let spoken = h3_text_lines(p);
    if let Some(req) = arr(input, "dialogue") {
        let have: Vec<String> = spoken.iter().map(|l| squash(l)).collect();
        for x in req {
            if let Some(line) = st(x, "line") {
                let want = squash(line);
                if !have.iter().any(|h| h == &want || h.contains(&want)) {
                    r.err(format!("requested line \"{line}\" missing or not verbatim inside <d>…</d>"));
                }
            }
        }
    }
    if dur > 0.0 {
        let ratio = speech_seconds(&spoken) / dur;
        if ratio > 1.4 {
            r.err(format!("dialogue needs about {:.1} s of speech in a {dur} s clip", ratio * dur));
        } else if ratio > 1.05 {
            r.warn(format!("dialogue is dense: about {:.1} s of speech in {dur} s", ratio * dur));
        }
    }
    if body("overall_soundscape").is_empty() {
        r.err("overall_soundscape must list concrete diegetic sound sources");
    }
    let music = body("non_diegetic_music");
    let music_wanted = input.get("constraints").and_then(|c| c.get("score_in_clip")).and_then(Value::as_bool) == Some(true);
    let na = {
        let m = music.trim_end_matches(['.', '=', '\n', ' ']).to_lowercase();
        m.is_empty() || m == "n/a" || m == "none" || m.starts_with("n/a") || m.starts_with("no music") || m.starts_with("no non-diegetic")
    };
    if !music_wanted && !na {
        r.err("non_diegetic_music must be N/A unless the request asks for score inside the clip");
    }
    for bad in ["===", "```"] {
        if p.contains(bad) {
            r.err(format!("the document must not contain \"{bad}\" separators"));
        }
    }
}

// ---------------------------------------------------------------- C02

fn c02(r: &mut Report, o: &Value) {
    need_str(r, o, "title", "output");
    need_str(r, o, "logline", "output");
    let chars = need_arr(r, o, "characters", "output");
    let ids: HashSet<&str> = chars.iter().filter_map(|c| st(c, "id")).collect();
    let scenes = need_arr(r, o, "scenes", "output");
    let mut beat_ids = HashSet::new();
    for (i, sc) in scenes.iter().enumerate() {
        let ctx = format!("scenes[{i}]");
        for k in ["scene_id", "location", "time", "summary"] {
            need_str(r, sc, k, &ctx);
        }
        for (j, b) in need_arr(r, sc, "beats", &ctx).iter().enumerate() {
            let bctx = format!("{ctx}.beats[{j}]");
            for k in ["beat_id", "event", "audience_info", "emotion"] {
                need_str(r, b, k, &bctx);
            }
            if let Some(id) = st(b, "beat_id") {
                if !beat_ids.insert(id.to_string()) {
                    r.err(format!("duplicate beat_id {id}"));
                }
            }
        }
        if let Some(lines) = arr(sc, "dialogue") {
            for d in lines {
                if let Some(sp) = st(d, "speaker") {
                    if !ids.contains(sp) {
                        r.err(format!("{ctx}: speaker {sp} is not a defined character id"));
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- C03

pub const C03_FIELDS: [&str; 16] = [
    "shot_id", "beat_id", "narrative_purpose", "shot_size", "camera_angle", "camera_position", "camera_motion",
    "subject_action", "start_state", "end_state", "dialogue", "duration", "coverage", "handles", "continuity", "transition",
];

fn c03(r: &mut Report, input: &Value, o: &Value) {
    let shots = need_arr(r, o, "shots", "output");
    let beats: HashSet<String> = input
        .pointer("/scene/beats")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|b| st(b, "beat_id").map(String::from)).collect())
        .unwrap_or_default();
    let mut ids = HashSet::new();
    let mut total = 0.0;
    for (i, sh) in shots.iter().enumerate() {
        let ctx = format!("shots[{i}]");
        for k in C03_FIELDS {
            if sh.get(k).is_none() {
                r.err(format!("{ctx}.{k} missing"));
            }
        }
        if let Some(id) = st(sh, "shot_id") {
            if !ids.insert(id.to_string()) {
                r.err(format!("duplicate shot_id {id}"));
            }
        }
        if let Some(sz) = st(sh, "shot_size") {
            if !SHOT_SIZES.contains(&sz) {
                r.err(format!("{ctx}.shot_size {sz} not in {SHOT_SIZES:?}"));
            }
        }
        if let Some(b) = st(sh, "beat_id") {
            if !beats.is_empty() && !beats.contains(b) {
                r.err(format!("{ctx}.beat_id {b} is not a beat of the scene"));
            }
        }
        let d = num(sh, "duration").unwrap_or(0.0);
        if d <= 0.0 {
            r.err(format!("{ctx}.duration must be positive seconds"));
        }
        total += d;
        if let Some(lines) = arr(sh, "dialogue") {
            let zh: usize = lines.iter().filter_map(|l| st(l, "line")).map(zh_chars).sum();
            if d > 0.0 && zh as f64 / d > 5.0 {
                r.err(format!("{ctx}: {zh} characters of dialogue cannot be spoken in {d} s"));
            }
        }
    }
    if let Some(target) = num(input, "target_duration_sec") {
        if target > 0.0 && ((total - target) / target).abs() > 0.25 {
            r.err(format!("shot durations sum to {total:.1} s, target {target} s (±25%)"));
        }
    }
    for b in &beats {
        if !shots.iter().any(|s| st(s, "beat_id") == Some(b.as_str())) {
            r.err(format!("beat {b} has no shot"));
        }
    }
}

// ---------------------------------------------------------------- C04

fn in01(v: &Value) -> bool {
    v.as_f64().map(|x| (0.0..=1.0).contains(&x)).unwrap_or(false)
}

fn c04(r: &mut Report, o: &Value) {
    for k in ["shot_id", "aspect_ratio", "composition_rule", "depth_of_field"] {
        need_str(r, o, k, "output");
    }
    let subjects = need_arr(r, o, "subjects", "output");
    for (i, s) in subjects.iter().enumerate() {
        let ctx = format!("subjects[{i}]");
        need_str(r, s, "id", &ctx);
        match s.get("bbox").and_then(Value::as_array) {
            Some(b) if b.len() == 4 && b.iter().all(in01) => {
                let (x0, y0, x1, y1) = (b[0].as_f64().unwrap(), b[1].as_f64().unwrap(), b[2].as_f64().unwrap(), b[3].as_f64().unwrap());
                if x0 >= x1 || y0 >= y1 {
                    r.err(format!("{ctx}.bbox must be [x0, y0, x1, y1] with x0<x1, y0<y1"));
                }
            }
            _ => r.err(format!("{ctx}.bbox must be four normalized numbers")),
        }
        match st(s, "depth_layer") {
            Some("foreground" | "midground" | "background") => {}
            _ => r.err(format!("{ctx}.depth_layer must be foreground, midground or background")),
        }
    }
    match o.get("focal_point").and_then(Value::as_array) {
        Some(p) if p.len() == 2 && p.iter().all(in01) => {}
        _ => r.err("focal_point must be [x, y] normalized"),
    }
    if num(o, "lens_mm").map(|x| !(8.0..=800.0).contains(&x)).unwrap_or(true) {
        r.err("lens_mm must be a focal length in millimetres");
    }
    if o.get("lighting").map(|l| !l.is_object()).unwrap_or(true) {
        r.err("lighting must be an object");
    }
}

// ---------------------------------------------------------------- C05

fn check_track(r: &mut Report, pts: &[Value], dur: Option<f64>, ctx: &str, pos_key: &str) {
    let mut last = -1.0;
    for (j, p) in pts.iter().enumerate() {
        let t = num(p, "time").unwrap_or(-1.0);
        if t < 0.0 || t <= last && j > 0 {
            r.err(format!("{ctx}[{j}].time must be increasing seconds"));
        }
        if let Some(d) = dur {
            if t > d + 1e-6 {
                r.err(format!("{ctx}[{j}].time beyond the shot duration"));
            }
        }
        last = t;
        match p.get(pos_key).and_then(Value::as_array) {
            Some(xy) if xy.len() >= 2 && xy.iter().take(2).all(in01) => {}
            _ => r.err(format!("{ctx}[{j}].{pos_key} must be normalized [x, y]")),
        }
    }
}

fn c05(r: &mut Report, input: &Value, o: &Value) {
    let dur = num(input, "duration_sec");
    let actors = need_arr(r, o, "actors", "output");
    for (i, a) in actors.iter().enumerate() {
        let ctx = format!("actors[{i}]");
        need_str(r, a, "actor", &ctx);
        need_str(r, a, "motion", &ctx);
        let tr = need_arr(r, a, "trajectory", &ctx);
        check_track(r, tr, dur, &format!("{ctx}.trajectory"), "position");
    }
    let cam = need_arr(r, o, "camera_path", "output");
    check_track(r, cam, dur, "camera_path", "position");
    need_arr(r, o, "attention_flow", "output");
    if arr(o, "continuity_constraints").is_none() {
        r.err("continuity_constraints must be an array");
    }
}

// ---------------------------------------------------------------- C06

fn c06(r: &mut Report, o: &Value) {
    let shots = need_arr(r, o, "shots", "output");
    for (i, sh) in shots.iter().enumerate() {
        let ctx = format!("shots[{i}]");
        need_str(r, sh, "shot_id", &ctx);
        need_str(r, sh, "coverage_role", &ctx);
        let cp = sh.get("camera_position");
        if cp.and_then(|c| num(c, "azimuth_deg")).is_none() || cp.and_then(|c| st(c, "height")).is_none() {
            r.err(format!("{ctx}.camera_position needs azimuth_deg and height"));
        }
        if num(sh, "lens_mm").is_none() {
            r.err(format!("{ctx}.lens_mm missing"));
        }
        let mv = sh.get("movement");
        for k in ["type", "speed", "start_framing", "end_framing"] {
            if mv.and_then(|m| st(m, k)).is_none() {
                r.err(format!("{ctx}.movement.{k} missing"));
            }
        }
    }
    let axis = o.get("axis");
    if axis.and_then(|a| st(a, "line")).is_none() || axis.and_then(|a| st(a, "side")).is_none() {
        r.err("axis needs line and side");
    }
}

// ---------------------------------------------------------------- C07

fn c07(r: &mut Report, o: &Value) {
    let states = need_arr(r, o, "states", "output");
    for (i, s) in states.iter().enumerate() {
        let ctx = format!("states[{i}]");
        need_str(r, s, "shot_id", &ctx);
        for k in ["start", "end"] {
            if s.get(k).map(|x| !x.is_object()).unwrap_or(true) {
                r.err(format!("{ctx}.{k} must be an object of attribute states"));
            }
        }
    }
    // The start state of a shot must equal the end state of the previous one,
    // unless a violation or an explicit change explains the difference.
    let explained: HashSet<(String, String)> = arr(o, "violations")
        .into_iter()
        .flatten()
        .chain(arr(o, "changes").into_iter().flatten())
        .filter_map(|v| Some((st(v, "shot_id")?.to_string(), st(v, "attribute")?.to_string())))
        .collect();
    for w in states.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let (Some(ae), Some(bs)) = (a.get("end").and_then(Value::as_object), b.get("start").and_then(Value::as_object)) else { continue };
        let sid = st(b, "shot_id").unwrap_or("").to_string();
        for (k, v) in ae {
            if let Some(v2) = bs.get(k) {
                if v != v2 && !explained.contains(&(sid.clone(), k.clone())) {
                    r.err(format!("{sid}: {k} changes between shots without a recorded violation or change"));
                }
            }
        }
    }
    if arr(o, "violations").is_none() {
        r.err("violations must be an array (empty when there are none)");
    }
    for (i, v) in arr(o, "violations").into_iter().flatten().enumerate() {
        let ctx = format!("violations[{i}]");
        for k in ["shot_id", "attribute", "issue", "fix"] {
            need_str(r, v, k, &ctx);
        }
    }
}

// ---------------------------------------------------------------- C08

fn c08(r: &mut Report, input: &Value, o: &Value) {
    let mode = st(o, "mode").unwrap_or("");
    if mode != "pre_edit" && mode != "post_edit" {
        r.err("mode must be pre_edit or post_edit");
    }
    if let Some(m) = st(input, "mode") {
        if m != mode {
            r.err(format!("mode must follow the request ({m})"));
        }
    }
    let tl = need_arr(r, o, "timeline", "output");
    let mut last_end = -1e-6;
    for (i, c) in tl.iter().enumerate() {
        let ctx = format!("timeline[{i}]");
        need_str(r, c, "shot_id", &ctx);
        let (a, b) = (num(c, "record_in").unwrap_or(-1.0), num(c, "record_out").unwrap_or(-1.0));
        if a < 0.0 || b <= a {
            r.err(format!("{ctx}: record_in < record_out required"));
        }
        if a + 1e-6 < last_end {
            r.err(format!("{ctx}: clips overlap on the picture track"));
        }
        last_end = b;
        need_str(r, c, "transition", &ctx);
    }
    for (i, op) in arr(o, "operations").into_iter().flatten().enumerate() {
        let ctx = format!("operations[{i}]");
        for k in ["operation", "transition", "purpose"] {
            need_str(r, op, k, &ctx);
        }
        if num(op, "position_sec").is_none() {
            r.err(format!("{ctx}.position_sec missing"));
        }
        if arr(op, "alternatives").map(|a| a.is_empty()).unwrap_or(true) {
            r.err(format!("{ctx}.alternatives must list at least one option"));
        }
    }
    if arr(o, "reshoot_requests").is_none() {
        r.err("reshoot_requests must be an array");
    }
}

// ---------------------------------------------------------------- C09

fn c09(r: &mut Report, input: &Value, o: &Value) {
    let dur = num(input, "duration_sec").unwrap_or(f64::MAX);
    let curve = need_arr(r, o, "emotion_curve", "output");
    let mut last = -1.0;
    for p in curve {
        let t = num(p, "time").unwrap_or(-1.0);
        if t <= last || t > dur + 1e-6 {
            r.err("emotion_curve times must increase within the duration");
            break;
        }
        last = t;
        if !p.get("value").map(in01).unwrap_or(false) {
            r.err("emotion_curve values must be in [0, 1]");
            break;
        }
    }
    let music = o.get("music");
    match music.and_then(|m| st(m, "mode")) {
        Some("music_first" | "story_first" | "co_design" | "none") => {}
        _ => r.err("music.mode must be music_first, story_first, co_design or none"),
    }
    let mut last = -1e-6;
    for s in music.and_then(|m| arr(m, "sections")).into_iter().flatten() {
        let (a, b) = (num(s, "start").unwrap_or(-1.0), num(s, "end").unwrap_or(-1.0));
        if a < last - 1e-6 || b <= a || b > dur + 1e-6 {
            r.err("music.sections must be ordered, non-overlapping and within the duration");
            break;
        }
        last = b;
    }
    for k in ["dialogue", "foley", "ambience"] {
        if arr(o, k).is_none() {
            r.err(format!("{k} must be an array"));
        }
    }
    if o.get("mix").map(|m| !m.is_object()).unwrap_or(true) {
        r.err("mix must be an object");
    }
}

// ---------------------------------------------------------------- C10

fn c10(r: &mut Report, o: &Value) {
    let Some(scores) = o.get("scores").and_then(Value::as_object) else {
        r.err("scores must be an object with the nine review dimensions");
        return;
    };
    for d in REVIEW_DIMS {
        match scores.get(d).and_then(Value::as_i64) {
            Some(x) if (1..=10).contains(&x) => {}
            _ => r.err(format!("scores.{d} must be an integer 1–10")),
        }
    }
    let issues = need_arr(r, o, "issues", "output");
    for (i, it) in issues.iter().enumerate() {
        let ctx = format!("issues[{i}]");
        for k in ["dimension", "location", "problem", "evidence", "fix"] {
            need_str(r, it, k, &ctx);
        }
        if let Some(d) = st(it, "dimension") {
            if !REVIEW_DIMS.contains(&d) {
                r.err(format!("{ctx}.dimension {d} is not a review dimension"));
            }
        }
    }
    need_str(r, o, "summary", "output");
}

// ---------------------------------------------------------------- C11

fn c11(r: &mut Report, input: &Value, o: &Value, reg: &Registry) {
    let cands: HashMap<&str, &Value> = arr(input, "candidates")
        .into_iter()
        .flatten()
        .filter_map(|c| Some((st(c, "id")?, c)))
        .collect();
    let commercial = input.pointer("/constraints/license").and_then(Value::as_str) == Some("commercial");
    let Some(model_id) = st(o, "base_model") else {
        r.err("base_model missing");
        return;
    };
    let Some(mc) = cands.get(model_id) else {
        r.err(format!("base_model {model_id} is not among the candidates"));
        return;
    };
    if st(mc, "type") != Some("model") {
        r.err(format!("{model_id} is not a base model"));
    }
    if st(mc, "availability") != Some("local") {
        r.err(format!("{model_id} is not available locally"));
    }
    if commercial && st(mc, "license_class") == Some("non_commercial") {
        r.err(format!("{model_id} is non-commercial; the project requires commercial use"));
    }
    let model = reg.get(model_id);
    let fam = model.and_then(|m| reg.family(&m.base_family));
    let mode = st(o, "task_mode").unwrap_or("");
    if let Some(m) = model {
        if !m.compatible_tasks.iter().any(|t| t == mode) {
            r.err(format!("task_mode {mode} is not supported by {model_id}"));
        }
    }
    if let Some(want) = input.pointer("/need/task_mode").and_then(Value::as_str) {
        if want != mode {
            r.err(format!("task_mode must be {want} as requested"));
        }
    }
    let loras = arr(o, "loras").cloned().unwrap_or_default();
    if let Some(f) = fam {
        if let Some(max) = f.adapters.max_loras {
            if loras.len() as u32 > max {
                r.err(format!("{} LoRAs exceed the family limit of {max}", loras.len()));
            }
        }
    }
    let mut chosen = HashSet::new();
    for (i, l) in loras.iter().enumerate() {
        let ctx = format!("loras[{i}]");
        let Some(id) = st(l, "id") else {
            r.err(format!("{ctx}.id missing"));
            continue;
        };
        let Some(c) = cands.get(id) else {
            r.err(format!("{ctx}: {id} is not among the candidates"));
            continue;
        };
        if st(c, "type") != Some("lora") {
            r.err(format!("{ctx}: {id} is not a LoRA"));
        }
        if st(c, "availability") != Some("local") {
            r.err(format!("{ctx}: {id} is not available locally"));
        }
        if commercial && st(c, "license_class") == Some("non_commercial") {
            r.err(format!("{ctx}: {id} is non-commercial"));
        }
        if let (Some(le), Some(me)) = (reg.get(id), model) {
            if !reg.lora_fits(le, me) {
                r.err(format!("{ctx}: {id} ({}) does not fit {model_id} ({})", le.lineage, me.base_family));
            }
            if !le.compatible_tasks.is_empty() && !le.compatible_tasks.iter().any(|t| t == mode) {
                r.err(format!("{ctx}: {id} is not made for {mode}"));
            }
            if let (Some(w), Some(wr)) = (num(l, "weight"), &le.weight_range) {
                if w < wr.min - 1e-9 || w > wr.max + 1e-9 {
                    r.err(format!("{ctx}: weight {w} outside {}–{}", wr.min, wr.max));
                }
            }
        }
        match st(l, "strength") {
            Some("low" | "recommended" | "high") => {}
            _ => r.err(format!("{ctx}.strength must be low, recommended or high")),
        }
        need_str(r, l, "purpose", &ctx);
        if !chosen.insert(id.to_string()) {
            r.err(format!("{ctx}: {id} listed twice"));
        }
    }
    for id in &chosen {
        if let Some(c) = cands.get(id.as_str()) {
            for k in arr(c, "known_conflicts").into_iter().flatten().filter_map(Value::as_str) {
                if chosen.contains(k) {
                    r.err(format!("{id} conflicts with {k}"));
                }
            }
        }
    }
    if arr(o, "rejected").map(|a| a.is_empty()).unwrap_or(true) {
        r.warn("rejected lists no candidates");
    }
    if let (Some(f), Some(c)) = (fam, o.get("canvas")) {
        if let Some(fr) = c.get("frames").and_then(Value::as_u64) {
            if !frames_legal(fr as u32, f.canvas.frame_rule.as_deref()) {
                r.err(format!("frames {fr} break the {:?} rule", f.canvas.frame_rule));
            }
        }
        if let Some(ar) = st(c, "aspect_ratio") {
            if !f.canvas.aspect_ratios.is_empty() && !f.canvas.aspect_ratios.iter().any(|a| a == ar) {
                r.err(format!("aspect_ratio {ar} not supported by {}", f.family));
            }
        }
    }
    need_str(r, o, "rationale", "output");
}

// ---------------------------------------------------------------- C12

fn c12(r: &mut Report, input: &Value, o: &Value, reg: &Registry) {
    let allowed: HashSet<&str> = input
        .pointer("/registry/models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(input.pointer("/registry/loras").and_then(Value::as_array).into_iter().flatten())
        .filter_map(|v| st(v, "id"))
        .collect();
    let shots = need_arr(r, o, "shots", "output");
    let shot_ids: HashSet<&str> = shots.iter().filter_map(|s| st(s, "shot_id")).collect();
    let total: f64 = shots.iter().filter_map(|s| num(s, "duration_sec")).sum();
    if let Some(want) = input.pointer("/preferences/duration_sec").and_then(Value::as_f64) {
        if want > 0.0 && ((total - want) / want).abs() > 0.2 {
            r.err(format!("shots sum to {total:.1} s, requested {want} s (±20%)"));
        }
    }
    let stages = need_arr(r, o, "stages", "output");
    let stage_ids: HashSet<&str> = stages.iter().filter_map(|s| st(s, "stage")).collect();
    let recipes = need_arr(r, o, "recipes", "output");
    let mut recipe_ids = HashSet::new();
    let mut covered = HashSet::new();
    for (i, rc) in recipes.iter().enumerate() {
        let ctx = format!("recipes[{i}]");
        for k in ["recipe_id", "stage", "target", "capability"] {
            need_str(r, rc, k, &ctx);
        }
        if let Some(id) = st(rc, "recipe_id") {
            if !recipe_ids.insert(id.to_string()) {
                r.err(format!("duplicate recipe_id {id}"));
            }
        }
        if let Some(sg) = st(rc, "stage") {
            if !stage_ids.contains(sg) {
                r.err(format!("{ctx}: stage {sg} is not declared"));
            }
        }
        if let Some(t) = st(rc, "target") {
            covered.insert(t.to_string());
        }
        let cap = st(rc, "capability").unwrap_or("");
        let platform = matches!(cap, "audio.tts" | "audio.foley" | "edit.render");
        let model = st(rc, "model").unwrap_or("");
        let me = reg.get(model);
        if !(platform && model.is_empty()) && (!allowed.contains(model) || me.is_none()) {
            r.err(format!("{ctx}: model {model} is not in the provided registry"));
        }
        if let Some(me) = me {
            let mode = st(rc, "task_mode").unwrap_or("");
            if !me.compatible_tasks.iter().any(|t| t == mode) {
                r.err(format!("{ctx}: {model} does not support {mode}"));
            }
            for l in arr(rc, "loras").into_iter().flatten() {
                let lid = st(l, "id").unwrap_or("");
                match reg.get(lid) {
                    Some(le) if allowed.contains(lid) => {
                        if !reg.lora_fits(le, me) {
                            r.err(format!("{ctx}: LoRA {lid} does not fit {model}"));
                        }
                        if let (Some(w), Some(wr)) = (num(l, "weight"), &le.weight_range) {
                            if w < wr.min - 1e-9 || w > wr.max + 1e-9 {
                                r.err(format!("{ctx}: LoRA {lid} weight {w} outside {}–{}", wr.min, wr.max));
                            }
                        }
                        if !matches!(st(l, "strength"), Some("low" | "recommended" | "high")) {
                            r.err(format!("{ctx}: LoRA {lid} strength must be low, recommended or high"));
                        }
                    }
                    _ => r.err(format!("{ctx}: LoRA {lid} is not in the provided registry")),
                }
            }
            if let (Some(f), Some(fr)) = (reg.family(&me.base_family), rc.pointer("/params/frames").and_then(Value::as_u64)) {
                if !frames_legal(fr as u32, f.canvas.frame_rule.as_deref()) {
                    r.err(format!("{ctx}: frames {fr} break the {:?} rule", f.canvas.frame_rule));
                }
            }
        }
    }
    for s in &shot_ids {
        if !covered.contains(*s) {
            r.err(format!("shot {s} has no recipe"));
        }
    }
    // Assets referenced by recipes must be declared in the request.
    let assets: HashSet<&str> = input.get("assets").and_then(Value::as_array).into_iter().flatten().filter_map(|a| st(a, "asset_id")).collect();
    for (i, rc) in recipes.iter().enumerate() {
        for x in arr(rc, "inputs").into_iter().flatten().filter_map(Value::as_str) {
            if let Some(a) = x.strip_prefix("asset:") {
                if !assets.contains(a) {
                    r.err(format!("recipes[{i}]: asset {a} is not declared in the request"));
                }
            }
        }
        if let Some(a) = rc.get("after") {
            if !a.as_array().is_some_and(|v| v.iter().all(Value::is_string)) {
                r.err(format!("recipes[{i}].after must be an array of recipe ids"));
            }
        }
    }
    // The execution graph is compiled from inputs/outputs, `after` and the stage order.
    if o.get("execution_graph").is_some() {
        r.warn("execution_graph is compiled by cinema-ir; the model-written graph is ignored");
    }
    if let Err(es) = crate::compile::compile_graph(o, crate::compile::GatePolicy::StageBarrier) {
        for e in es {
            r.err(format!("graph: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "subject_definitions:\n<Subject 1> is the Scene (a porch) in <Picture 1>.\n<Subject 2> is the Character (Claire) in <Picture 2>.\n\nsummary:\nClaire faces her mother.\n\nretention_analysis:\n<Subject 1> (appears in [Shot 1]): fully_preserved - layout.\n\ndetailed_description:\n[Shot 1] Visual references: porch <Subject 1>. A wide shot.\n[Shot 2] At 00:04.500, a close-up. Claire says, <d>[English] Don't pretend you forgot.</d>\n\noverall_soundscape:\nwind, footsteps.\n\nnon_diegetic_music:\nN/A\n";

    #[test]
    fn h3_text_parts() {
        let s: Vec<&str> = h3_text_sections(DOC).iter().map(|x| x.2).collect();
        assert_eq!(s, H3_SECTIONS);
        let dd_start = DOC.find("detailed_description:").unwrap();
        assert_eq!(h3_text_shots(&DOC[dd_start..]), vec![(1, None), (2, Some(4.5))]);
        assert_eq!(h3_text_shots("x: see [Shot 1] here\n[Shot 1] A.\n"), vec![(1, None)]);
        assert_eq!(h3_text_lines(DOC), vec!["Don't pretend you forgot.".to_string()]);
        assert_eq!(tag_numbers(DOC, "Picture"), vec![1, 2]);
        assert!((speech_seconds(&h3_text_lines(DOC)) - 4.0 / 2.7).abs() < 1e-9);
    }
}
