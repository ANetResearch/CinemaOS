//! The production of a short film from a brief (docs/topics/studio.rst).
//!
//! `brief.json` → C02 script → C03 storyboard of every scene → a reference picture of every
//! character and location (C01 for the picture model, then the media service) → for every shot C01
//! for MiniMax H3, rendered by `cinema_ir::h3`, then the media service with the shot's reference
//! pictures → FFmpeg joins the clips into `film.mp4`.
//!
//! Every step writes its record into the production directory under a name that carries a digest of
//! the step's input, and is skipped when that record is there: an interrupted production goes on
//! where it stopped, and a changed brief, script or storyboard redoes exactly the steps it feeds.
//! `record.json` gathers the prompts, seeds, durations and validator findings of every step, with an
//! empty `issues` list per shot for the review of the clips.

use crate::gateway::{Media, Text};
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use cinema_ir::registry::Registry;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Studio {
    pub text: Text,
    pub media: Media,
    pub reg: Registry,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub dir: PathBuf,
}

/// The prompt limit of the video service, in characters.
const PROMPT_LIMIT: usize = 20_000;
/// Reference pictures a video job takes: `image`, `image_2` … `image_9`.
const MAX_PICTURES: usize = 9;

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

fn write_json(p: &Path, v: &Value) -> Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(&tmp, p)?;
    Ok(())
}

/// The record at `path`, made by `f` when it is not there yet.
async fn step<F, Fut>(path: &Path, f: F) -> Result<Value>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<Value>>,
{
    if let Some(v) = read_json(path) {
        return Ok(v);
    }
    let v = f().await?;
    write_json(path, &v)?;
    Ok(v)
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// A field as a clause of a Chinese sentence: trimmed, without its closing full stop.
fn clause(x: &str) -> &str {
    x.trim().trim_end_matches(['。', '.', '；', ';'])
}

/// A file name part made of letters, digits, `-` and `_`.
fn safe(x: &str) -> String {
    let t: String = x.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if t.is_empty() { "x".into() } else { t }
}

/// Eight hex digits of the SHA-256 of a step input.
fn digest(v: &Value) -> String {
    let h = Sha256::digest(serde_json::to_vec(v).unwrap_or_default());
    h[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// A media seed fixed by the production seed and the job's key.
fn seed(base: u64, key: &str) -> u64 {
    let h = Sha256::digest(format!("{base}:{key}").as_bytes());
    u64::from_be_bytes(h[..8].try_into().unwrap()) % (1 << 31)
}

fn shot_size(code: &str) -> String {
    let zh = match code {
        "ELS" => "大远景",
        "LS" => "远景",
        "FS" => "全景",
        "MLS" => "中全景",
        "MS" => "中景",
        "MCU" => "中近景",
        "CU" => "特写",
        "BCU" => "大特写",
        "ECU" => "极特写",
        _ => return code.to_string(),
    };
    format!("{zh}（{code}）")
}

fn angle(code: &str) -> String {
    match code {
        "eye_level" => "平视".into(),
        "high_angle" | "high" => "俯拍".into(),
        "low_angle" | "low" => "仰拍".into(),
        "overhead" | "top_down" | "birds_eye" => "顶拍".into(),
        "dutch" | "dutch_angle" => "倾斜构图".into(),
        x => x.replace('_', " "),
    }
}

/// Width and height of a reference picture: about one megapixel, both multiples of 16.
fn picture_size(aspect: &str) -> (u32, u32) {
    match aspect {
        "16:9" => (1280, 720),
        "9:16" => (720, 1280),
        "4:3" => (1152, 864),
        "3:4" => (864, 1152),
        "3:2" => (1248, 832),
        "2:3" => (832, 1248),
        _ => (1024, 1024),
    }
}

/// MIME type and file extension of a picture, from its first bytes.
fn picture_kind(b: &[u8]) -> (&'static str, &'static str) {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        ("image/png", "png")
    } else if b.starts_with(&[0xFF, 0xD8]) {
        ("image/jpeg", "jpg")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        ("image/webp", "webp")
    } else {
        ("application/octet-stream", "bin")
    }
}

/// The names a storyboard may use for a character: the full name and, for a Chinese name of three
/// or four characters, the given name without the one-character surname ("陆小满" → "小满").
fn name_forms(name: &str) -> Vec<String> {
    let n = name.chars().count();
    let mut forms = vec![];
    if n > 0 {
        forms.push(name.to_string());
    }
    if (3..=4).contains(&n) && name.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        forms.push(name.chars().skip(1).collect());
    }
    forms
}

/// The characters a shot shows: speakers of its lines, and characters whose name (full or given),
/// id or role (the first clause of the description, when short) its action or framing mentions.
fn present(shot: &Value, chars: &[Value]) -> Vec<usize> {
    let text = ["subject_action", "start_state", "end_state"].iter().map(|k| s(shot, k)).collect::<Vec<_>>().join(" ");
    let speakers: Vec<&str> = shot["dialogue"].as_array().into_iter().flatten().filter_map(|d| d["speaker"].as_str()).collect();
    chars
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let id = s(c, "id");
            let role = s(c, "description").split(['，', ',', '。', '；']).next().unwrap_or("").trim();
            speakers.contains(&id)
                || name_forms(s(c, "name")).iter().any(|f| text.contains(f.as_str()))
                || (id.chars().count() >= 2 && text.contains(id))
                || (!role.is_empty() && role.chars().count() <= 8 && text.contains(role))
        })
        .map(|(i, _)| i)
        .collect()
}

/// A reference picture of a character or location.
struct Picture {
    id: String,
    /// File name of its records: the id and the digest of its C01 input.
    stem: String,
    kind: &'static str,
    description: String,
    file: Option<PathBuf>,
}

impl Studio {
    fn note(&self, label: &str, rec: &Value) {
        let rep = &rec["report"];
        let tries = rec["attempts"].as_array().map_or(0, Vec::len);
        let tokens: u64 = rec["attempts"].as_array().into_iter().flatten().filter_map(|a| a["tokens"].as_u64()).sum();
        let at_cap = rec["attempts"].as_array().into_iter().flatten().any(|a| a["retried_at_cap"] == true);
        println!(
            "{label}: {:.0} s, {tokens} tokens, {} attempt(s){}, {}",
            rec["seconds"].as_f64().unwrap_or(0.0),
            tries,
            if at_cap { ", asked again at the cap" } else { "" },
            if rep["ok"] == true { "valid".to_string() } else { format!("{} validation error(s)", rep["errors"].as_array().map_or(0, Vec::len)) }
        );
    }

    fn card(&self, family: &str) -> Result<Value> {
        Ok(self.reg.family(family).ok_or_else(|| anyhow!("family {family} is not in the family file"))?.card())
    }

    pub async fn produce(&self, plan_only: bool) -> Result<()> {
        let brief = read_json(&self.dir.join("brief.json")).ok_or_else(|| anyhow!("{}/brief.json is missing or not JSON", self.dir.display()))?;
        let base_seed = brief["seed"].as_u64().unwrap_or(1);
        let aspect = brief["aspect_ratio"].as_str().unwrap_or("16:9").to_string();
        let (format, style) = (s(&brief, "format"), s(&brief, "style"));
        let total = brief["duration_sec"].as_f64().unwrap_or(30.0);
        for d in ["assets", "shots", "review"] {
            std::fs::create_dir_all(self.dir.join(d))?;
        }

        // 1. Script: the brief's own script (C02 output format) when it has one, else C02.
        let script = if brief["script"].is_object() {
            json!({"output": brief["script"], "task": "C02", "source": "brief"})
        } else {
            let c02_in = json!({"idea": brief["idea"], "format": format, "duration_sec": total, "aspect_ratio": aspect, "constraints": brief["constraints"]});
            let script = step(&self.dir.join(format!("script-{}.json", digest(&c02_in))), || self.text.ask("C02", &c02_in, &self.reg)).await?;
            self.note("C02 script", &script);
            script
        };
        let sc = &script["output"];
        let title = s(sc, "title");
        let chars = sc["characters"].as_array().cloned().unwrap_or_default();
        let scenes = sc["scenes"].as_array().cloned().unwrap_or_default();
        if scenes.is_empty() {
            bail!("the script has no scenes");
        }
        let names: HashMap<&str, &str> = chars.iter().map(|c| (s(c, "id"), if s(c, "name").is_empty() { s(c, "id") } else { s(c, "name") })).collect();

        // 2. Storyboard of every scene, the film's length shared out evenly.
        let mut boards = vec![];
        for scene in &scenes {
            let mut scene_in = scene.clone();
            scene_in["characters"] = json!(chars.iter().map(|c| json!({"id": c["id"], "description": c["description"]})).collect::<Vec<_>>());
            let board_format = brief["storyboard_format"].as_str().unwrap_or(format);
            let c03_in = json!({"aspect_ratio": aspect, "format": board_format, "scene": scene_in, "target_duration_sec": (total / scenes.len() as f64).round()});
            let id = s(scene, "scene_id");
            let b = step(&self.dir.join(format!("storyboard-{}-{}.json", safe(id), digest(&c03_in))), || self.text.ask("C03", &c03_in, &self.reg)).await?;
            self.note(&format!("C03 storyboard {id}"), &b);
            boards.push((scene, b));
        }

        // 3. Reference pictures: every character, then the location of every scene.
        let image_card = self.card("minimax-h3-image")?;
        let mut people = vec![];
        for c in &chars {
            // The first sentence of a script's character description is the appearance; the rest
            // (manner, history) would turn the reference picture into a scene.
            let looks = s(c, "description").split('。').next().unwrap_or("");
            let req = format!(
                "为{format}《{title}》制作角色“{}”的定妆参考图，供后续视频生成作人物参考：{}。全身正面站立，双臂自然下垂，神情平静，纯浅灰色无缝背景，柔和均匀的影棚光。只写人物的外貌、服装和定妆照的拍法，不添加道具、家具或场景；画面中只有这一个人物，不出现文字、标志或水印。提示词用英文书写。整体风格：{}。",
                names[s(c, "id")], clause(looks), clause(style)
            );
            people.push(self.picture(&brief, &format!("char-{}", safe(s(c, "id"))), "character", &req, "2:3", &image_card, base_seed, plan_only).await?);
        }
        let mut places = HashMap::new();
        for scene in &scenes {
            let req = format!(
                "为{format}《{title}》制作场景空镜参考图，供后续视频生成作场景参考。地点：{}。时间：{}。用广角全景交代整个空间的布局、主要陈设和光源方向。画面中不出现任何人物，不出现文字、标志或水印。提示词用英文书写。整体风格：{}。",
                clause(s(scene, "location")), clause(s(scene, "time")), clause(style)
            );
            let p = self.picture(&brief, &format!("loc-{}", safe(s(scene, "scene_id"))), "location", &req, &aspect, &image_card, base_seed, plan_only).await?;
            places.insert(s(scene, "scene_id").to_string(), p);
        }

        // 4. Clips: the shots of each beat are made together, with hard cuts between them.
        let h3_card = self.card("minimax-h3")?;
        let beats: HashMap<&str, &Value> = scenes.iter().flat_map(|sc| sc["beats"].as_array().into_iter().flatten()).map(|b| (s(b, "beat_id"), b)).collect();
        let target = total / scenes.len() as f64;
        let plans: Vec<(&Value, Vec<Clip>, f64)> = boards
            .iter()
            .map(|(scene, b)| {
                let (c, scale) = clips(b["output"]["shots"].as_array().map_or(&[][..], Vec::as_slice), target);
                (*scene, c, scale)
            })
            .collect();
        let all: usize = plans.iter().map(|(_, c, _)| c.len()).sum();
        let mut keys = vec![];
        let mut failed = vec![];
        let mut n = 0;
        for (scene, clips, scale) in &plans {
            if (*scale - 1.0).abs() > 1e-9 {
                println!("storyboard {}: shot durations scaled by {scale:.2} to the target of {target:.0} s", s(scene, "scene_id"));
            }
            for clip in clips {
                n += 1;
                let key = format!("{}-K{n:02}", safe(s(scene, "scene_id")));
                let mut who: Vec<usize> = clip.shots.iter().flat_map(|sh| present(sh, &chars)).collect();
                who.sort_unstable();
                who.dedup();
                let mut refs: Vec<&Picture> = who.into_iter().map(|i| &people[i]).collect();
                refs.truncate(MAX_PICTURES - 1);
                refs.extend(places.get(s(scene, "scene_id")));
                let ctx = ClipCtx { brief: &brief, format, title, style, aspect: &aspect, scene, n, all, names: &names, beats: &beats, card: &h3_card, base_seed, scale: *scale };
                match self.clip(&ctx, &key, clip, &refs, plan_only).await {
                    Ok(stem) => keys.push(stem),
                    Err(e) => {
                        println!("clip {key}: {e:#}");
                        failed.push(key);
                    }
                }
            }
        }

        // 5. Film.
        let film = if plan_only || !failed.is_empty() { None } else { Some(self.cut(&keys)?) };
        self.record(&brief, &script, &boards, &people, &places, &keys, film.as_ref())?;
        if !failed.is_empty() {
            bail!("{} clip(s) failed: {}; run again to retry them", failed.len(), failed.join(", "));
        }
        Ok(())
    }

    /// Writes the C01 record of a reference picture and makes the picture.
    #[allow(clippy::too_many_arguments)]
    async fn picture(&self, brief: &Value, id: &str, kind: &'static str, req: &str, aspect: &str, card: &Value, base_seed: u64, plan_only: bool) -> Result<Picture> {
        let input = json!({
            "user_level": "director", "request_text": req, "target": {"family": "minimax-h3-image", "mode": "t2i"}, "family_card": card,
            "references": [], "dialogue": [], "constraints": {"aspect_ratio": aspect, "resolution": "1k"},
        });
        let stem = format!("{id}-{}", digest(&input));
        let path = self.dir.join("assets").join(format!("{stem}.json"));
        let mut rec = step(&path, || async { Ok(json!({"id": id, "stem": stem, "kind": kind, "c01": self.text.ask("C01", &input, &self.reg).await?})) }).await?;
        self.note(&format!("C01 picture {id}"), &rec["c01"]);
        let prompt = rec["c01"]["output"]["prompt"].as_str().ok_or_else(|| anyhow!("picture {id}: C01 gave no prompt"))?.to_string();
        if !plan_only && rec["image"]["file"].as_str().map_or(true, |f| !self.dir.join(f).exists()) {
            let workflow = brief.pointer("/image/workflow").and_then(Value::as_str).unwrap_or("A70");
            let sd = seed(base_seed, id);
            let (width, height) = picture_size(aspect);
            let body = json!({"workflow": workflow, "prompt": prompt, "width": width, "height": height, "seed": sd});
            let (file, job, secs) = self.media.run(&body).await.with_context(|| format!("picture {id}"))?;
            let name = format!("assets/{stem}.{}", picture_kind(&file).1);
            std::fs::write(self.dir.join(&name), &file)?;
            rec["image"] = json!({"workflow": workflow, "seed": sd, "aspect_ratio": aspect, "width": width, "height": height, "file": name, "bytes": file.len(), "seconds": secs, "job": job});
            write_json(&path, &rec)?;
            println!("picture {id}: {secs:.0} s, {} KB", file.len() / 1024);
        }
        let file = rec["image"]["file"].as_str().map(|f| self.dir.join(f));
        Ok(Picture { id: id.to_string(), stem, kind, description: prompt, file })
    }

    /// Writes the C01 record and prompt of a shot and makes its clip.
    /// Writes the C01 record and prompt of a clip and makes the clip. Returns the stem of its records.
    async fn clip(&self, c: &ClipCtx<'_>, key: &str, clip: &Clip<'_>, refs: &[&Picture], plan_only: bool) -> Result<String> {
        let mut dialogue = vec![];
        for sh in &clip.shots {
            for d in sh["dialogue"].as_array().into_iter().flatten() {
                dialogue.push(json!({"speaker": c.names.get(s(d, "speaker")).copied().unwrap_or(s(d, "speaker")), "line": d["line"]}));
            }
        }
        let references: Vec<Value> = refs
            .iter()
            .enumerate()
            .map(|(i, p)| json!({"slot": format!("<Picture {}>", i + 1), "asset_id": p.id, "kind": p.kind, "description": p.description}))
            .collect();
        let input = json!({
            "user_level": "director", "request_text": clip_request(c, clip),
            "target": {"family": "minimax-h3", "mode": "ref2va"}, "family_card": c.card,
            "references": references, "dialogue": dialogue,
            "constraints": {"aspect_ratio": c.aspect, "duration_sec": clip.seconds, "score_in_clip": false},
        });
        let stem = format!("{key}-{}", digest(&input));
        let path = self.dir.join("shots").join(format!("{stem}.json"));
        let mut rec = step(&path, || async {
            let c01 = self.text.ask("C01", &input, &self.reg).await?;
            let prompt = cinema_ir::h3::render(&c01["output"]).map_err(|e| anyhow!("H3 render: {e}"))?;
            Ok(json!({
                "key": key, "stem": stem, "scene_id": c.scene["scene_id"], "beat": clip.beat, "shots": clip.shots, "lengths": clip.lengths,
                "scale": c.scale, "seconds": clip.seconds, "references": refs.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), "c01": c01, "prompt": prompt,
            }))
        })
        .await?;
        self.note(&format!("C01 clip {key} ({} shot(s), {} s)", clip.shots.len(), clip.seconds), &rec["c01"]);
        let prompt = s(&rec, "prompt").to_string();
        std::fs::write(self.dir.join("shots").join(format!("{stem}.prompt.txt")), &prompt)?;
        if prompt.chars().count() > PROMPT_LIMIT {
            bail!("the rendered prompt has {} characters, over the limit of {PROMPT_LIMIT}", prompt.chars().count());
        }
        let file_path = self.dir.join("shots").join(format!("{stem}.mp4"));
        if plan_only || file_path.exists() {
            return Ok(stem);
        }
        let video = c.brief.get("video").cloned().unwrap_or(json!({}));
        let sd = seed(c.base_seed, key);
        // The service takes the size as one of its labels ("0.4", "0.7", "1.0").
        let megapixels = match &video["megapixels"] {
            Value::String(x) => x.clone(),
            Value::Number(x) => x.to_string(),
            _ => "0.7".to_string(),
        };
        let mut body = json!({
            "workflow": video["workflow"].as_str().unwrap_or("A302"), "prompt": prompt, "aspect_ratio": c.aspect,
            "megapixels": megapixels, "seconds": clip.seconds, "seed": sd,
        });
        for (i, p) in refs.iter().enumerate() {
            let file = p.file.as_ref().ok_or_else(|| anyhow!("picture {} has not been made", p.id))?;
            let raw = std::fs::read(file)?;
            let field = if i == 0 { "image".to_string() } else { format!("image_{}", i + 1) };
            body[field] = json!(format!("data:{};base64,{}", picture_kind(&raw).0, base64::engine::general_purpose::STANDARD.encode(&raw)));
        }
        let (file, job, secs) = self.media.run(&body).await.with_context(|| format!("clip {key}"))?;
        std::fs::write(&file_path, &file)?;
        rec["video"] = json!({"workflow": body["workflow"], "seed": sd, "seconds_requested": clip.seconds, "megapixels": body["megapixels"], "file": format!("shots/{stem}.mp4"), "bytes": file.len(), "seconds": secs, "job": job});
        write_json(&path, &rec)?;
        println!("clip {key}: {secs:.0} s, {} MB", file.len() / (1 << 20));
        Ok(stem)
    }

    fn run(&self, cmd: &mut Command) -> Result<String> {
        let out = cmd.output().with_context(|| format!("{:?}", cmd.get_program()))?;
        if !out.status.success() {
            bail!("{:?} failed: {}", cmd.get_program(), String::from_utf8_lossy(&out.stderr).chars().rev().take(800).collect::<String>().chars().rev().collect::<String>());
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr))
    }

    fn probe(&self, file: &Path, entries: &str, stream: Option<&str>) -> Result<String> {
        let mut c = Command::new(&self.ffprobe);
        c.args(["-v", "error"]);
        if let Some(st) = stream {
            c.args(["-select_streams", st]);
        }
        c.args(["-show_entries", entries, "-of", "default=nw=1:nk=1"]).arg(file);
        Ok(self.run(&mut c)?.trim().to_string())
    }

    /// Joins the clips in shot order into `film.mp4` and takes three review frames of every clip.
    fn cut(&self, keys: &[String]) -> Result<Value> {
        let clips: Vec<PathBuf> = keys.iter().map(|k| self.dir.join("shots").join(format!("{k}.mp4"))).collect();
        let with_audio = clips.iter().all(|c| self.probe(c, "stream=index", Some("a")).map(|o| !o.is_empty()).unwrap_or(false));
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-y", "-v", "error"]);
        let mut graph = String::new();
        for (i, c) in clips.iter().enumerate() {
            cmd.arg("-i").arg(c);
            graph.push_str(&format!("[{i}:v:0]fps=24,setsar=1[v{i}];"));
            if with_audio {
                graph.push_str(&format!("[{i}:a:0]aresample=48000[a{i}];"));
            }
        }
        for i in 0..clips.len() {
            graph.push_str(&format!("[v{i}]"));
            if with_audio {
                graph.push_str(&format!("[a{i}]"));
            }
        }
        graph.push_str(&format!("concat=n={}:v=1:a={}[v]{}", clips.len(), u8::from(with_audio), if with_audio { "[a]" } else { "" }));
        cmd.args(["-filter_complex", &graph, "-map", "[v]"]);
        if with_audio {
            cmd.args(["-map", "[a]", "-c:a", "aac", "-b:a", "192k"]);
        }
        cmd.args(["-c:v", "libx264", "-crf", "16", "-preset", "slow", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]).arg(self.dir.join("film.mp4"));
        self.run(&mut cmd)?;
        let film = self.dir.join("film.mp4");
        let seconds: f64 = self.probe(&film, "format=duration", None)?.parse().unwrap_or(0.0);
        for (k, c) in keys.iter().zip(&clips) {
            let d: f64 = self.probe(c, "format=duration", None)?.parse().unwrap_or(0.0);
            for (j, at) in [0.1, 0.5, 0.92].iter().enumerate() {
                let out = self.dir.join("review").join(format!("{k}-{}.jpg", j + 1));
                self.run(Command::new(&self.ffmpeg).args(["-y", "-v", "error", "-ss", &format!("{:.2}", d * at), "-i"]).arg(c).args(["-frames:v", "1", "-q:v", "3"]).arg(&out))?;
            }
        }
        println!("film.mp4: {seconds:.1} s from {} clips{}", clips.len(), if with_audio { "" } else { ", without sound (a clip has none)" });
        Ok(json!({"file": "film.mp4", "seconds": seconds, "clips": keys, "audio": with_audio, "encode": "H.264 CRF 16, AAC 192 kb/s"}))
    }

    /// Gathers prompts, seeds, durations and validator findings into `record.json`.
    #[allow(clippy::too_many_arguments)]
    fn record(&self, brief: &Value, script: &Value, boards: &[(&Value, Value)], people: &[Picture], places: &HashMap<String, Picture>, keys: &[String], film: Option<&Value>) -> Result<()> {
        let llm = |r: &Value| {
            json!({
                "seconds": r["seconds"], "ok": r["report"]["ok"], "errors": r["report"]["errors"], "warnings": r["report"]["warnings"],
                "attempts": r["attempts"].as_array().map(|a| a.iter().map(|x| json!({"tokens": x["tokens"], "finish": x["finish"], "sampling": x["sampling"], "retried_at_cap": x["retried_at_cap"], "seconds": x["seconds"]})).collect::<Vec<_>>()),
            })
        };
        let pictures: Vec<Value> = people
            .iter()
            .chain(places.values())
            .filter_map(|p| read_json(&self.dir.join("assets").join(format!("{}.json", p.stem))))
            .map(|r| json!({"id": r["id"], "kind": r["kind"], "prompt": r["c01"]["output"]["prompt"], "c01": llm(&r["c01"]), "image": r["image"]}))
            .collect();
        // Review notes written into an earlier record stay with their clip.
        let earlier = read_json(&self.dir.join("record.json")).unwrap_or(Value::Null);
        let noted: HashMap<&str, &Value> = earlier["shots"].as_array().into_iter().flatten().filter_map(|x| Some((x["stem"].as_str()?, &x["issues"]))).collect();
        let shots: Vec<Value> = keys
            .iter()
            .filter_map(|k| read_json(&self.dir.join("shots").join(format!("{k}.json"))))
            .map(|r| {
                let k = s(&r, "stem");
                json!({
                    "key": r["key"], "stem": k, "scene_id": r["scene_id"], "beat": r["beat"], "seconds": r["seconds"], "scale": r["scale"],
                    "shots": r["shots"].as_array().into_iter().flatten().zip(r["lengths"].as_array().into_iter().flatten()).map(|(sh, l)| json!({
                        "shot_id": sh["shot_id"], "shot_size": sh["shot_size"], "storyboard_duration": sh["duration"], "planned": l, "dialogue": sh["dialogue"],
                    })).collect::<Vec<_>>(),
                    "references": r["references"], "c01": llm(&r["c01"]),
                    "prompt_file": format!("shots/{k}.prompt.txt"), "prompt_chars": s(&r, "prompt").chars().count(),
                    "video": r["video"], "review_frames": (1..=3).map(|j| format!("review/{k}-{j}.jpg")).collect::<Vec<_>>(),
                    "issues": noted.get(k).map_or(json!([]), |v| (*v).clone()),
                })
            })
            .collect();
        let rec = json!({
            "title": script["output"]["title"], "logline": script["output"]["logline"], "brief": brief,
            "script": llm(script), "storyboards": boards.iter().map(|(sc, b)| json!({"scene_id": sc["scene_id"], "shots": b["output"]["shots"].as_array().map_or(0, Vec::len), "c01": llm(b)})).collect::<Vec<_>>(),
            "pictures": pictures, "shots": shots, "film": film,
            "production_issues": earlier.get("production_issues").cloned().unwrap_or(json!([])), "review": earlier["review"],
        });
        write_json(&self.dir.join("record.json"), &rec)
    }
}

/// Shortest and longest clip the media service makes, in seconds; a clip under `MIN_CLIP` joins its
/// neighbour when the two fit together.
const MIN_CLIP: f64 = 4.0;
const MAX_CLIP: f64 = 15.0;

/// Consecutive storyboard shots made in one generation, with hard cuts between them.
struct Clip<'a> {
    shots: Vec<&'a Value>,
    /// The beat ids it covers, joined with `+`.
    beat: String,
    /// Whole seconds requested from the media service.
    seconds: u64,
    /// Planned length of each shot within those seconds.
    lengths: Vec<f64>,
}

fn duration(shot: &Value) -> f64 {
    shot["duration"].as_f64().filter(|d| *d > 0.0).unwrap_or(3.0)
}

/// Groups a storyboard into clips, one per beat, and fits it to the target length: when the shot
/// durations add up to more than 10% off the target, every duration is scaled by the same factor
/// (returned). Clips under `MIN_CLIP` join their neighbour; clips over `MAX_CLIP` are split.
fn clips(shots: &[Value], target: f64) -> (Vec<Clip<'_>>, f64) {
    let total: f64 = shots.iter().map(duration).sum();
    let scale = if total > 0.0 && target > 0.0 && (total / target - 1.0).abs() > 0.10 { target / total } else { 1.0 };
    let len = |g: &[&Value]| g.iter().map(|x| duration(x) * scale).sum::<f64>();
    let mut groups: Vec<Vec<&Value>> = vec![];
    for sh in shots {
        match groups.last_mut() {
            Some(g) if g[0]["beat_id"] == sh["beat_id"] => g.push(sh),
            _ => groups.push(vec![sh]),
        }
    }
    let mut joined: Vec<Vec<&Value>> = vec![];
    for g in groups {
        if let Some(last) = joined.last_mut() {
            if (len(last) < MIN_CLIP || len(&g) < MIN_CLIP) && len(last) + len(&g) <= MAX_CLIP {
                last.extend(g);
                continue;
            }
        }
        joined.push(g);
    }
    let mut out = vec![];
    for g in joined {
        let mut cur: Vec<&Value> = vec![];
        for sh in g {
            if !cur.is_empty() && len(&cur) + duration(sh) * scale > MAX_CLIP {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(sh);
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    let clips = out
        .into_iter()
        .map(|g| {
            let planned = len(&g);
            let seconds = planned.round().clamp(2.0, MAX_CLIP) as u64;
            let lengths = g.iter().map(|x| (duration(x) * scale * seconds as f64 / planned * 10.0).round() / 10.0).collect();
            let mut beats: Vec<&str> = g.iter().map(|x| s(x, "beat_id")).collect();
            beats.dedup();
            Clip { beat: beats.join("+"), seconds, lengths, shots: g }
        })
        .collect();
    (clips, scale)
}

/// What every clip of a production shares.
struct ClipCtx<'a> {
    brief: &'a Value,
    format: &'a str,
    title: &'a str,
    style: &'a str,
    aspect: &'a str,
    scene: &'a Value,
    n: usize,
    all: usize,
    names: &'a HashMap<&'a str, &'a str>,
    beats: &'a HashMap<&'a str, &'a Value>,
    card: &'a Value,
    base_seed: u64,
    scale: f64,
}

/// An event without the time stamps a script may lead it with ("00:05—00:09，…").
fn event(x: &str) -> &str {
    match x.split_once('，') {
        Some((head, rest)) if !head.is_empty() && head.chars().all(|c| c.is_ascii_digit() || ":：—-–~ .".contains(c)) => rest,
        _ => x,
    }
}

/// The director's request for one clip, written from its storyboard shots and their beats.
fn clip_request(c: &ClipCtx, clip: &Clip) -> String {
    let k = clip.shots.len();
    let mut t = format!(
        "为{}《{}》拍第{}段（共{}段），{}秒，{}画幅，{}。地点：{}；时间：{}。",
        c.format, c.title, c.n, c.all, clip.seconds, c.aspect,
        if k == 1 { "单个连续镜头".to_string() } else { format!("这一段包含{k}个镜头，镜头之间硬切") },
        clause(s(c.scene, "location")), clause(s(c.scene, "time")),
    );
    let mut seen = vec![];
    for sh in &clip.shots {
        let id = s(sh, "beat_id");
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        if let Some(b) = c.beats.get(id) {
            t.push_str(&format!("叙事节拍：{}；观众应得知：{}；情绪：{}。", clause(event(s(b, "event"))), clause(s(b, "audience_info")), clause(s(b, "emotion"))));
        }
    }
    for (i, (sh, len)) in clip.shots.iter().zip(&clip.lengths).enumerate() {
        let head = if k == 1 { String::new() } else { format!("镜头{}，{len}秒：", i + 1) };
        t.push_str(&format!(
            "{head}景别{}，{}；机位：{}；运镜：{}；起始画面：{}；人物动作：{}；结束画面：{}。",
            shot_size(s(sh, "shot_size")), angle(s(sh, "camera_angle")),
            clause(s(sh, "camera_position")), clause(s(sh, "camera_motion")),
            clause(s(sh, "start_state")), clause(s(sh, "subject_action")), clause(s(sh, "end_state")),
        ));
        for d in sh["dialogue"].as_array().into_iter().flatten() {
            let who = c.names.get(s(d, "speaker")).copied().unwrap_or(s(d, "speaker"));
            t.push_str(&format!("{}{who}说：「{}」。", if k == 1 { String::new() } else { format!("镜头{}中", i + 1) }, clause(s(d, "line"))));
        }
    }
    if clip.shots.iter().all(|sh| sh["dialogue"].as_array().map_or(true, Vec::is_empty)) {
        t.push_str("这一段没有台词。");
    }
    t.push_str(&format!("整体风格：{}。不配乐，不出现字幕、文字或标志。", clause(c.style)));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_are_found_by_speech_name_id_or_role() {
        let chars = vec![
            json!({"id": "grandpa", "name": "老周", "description": "修表匠，七十二岁，戴老花镜。"}),
            json!({"id": "girl", "name": "小禾", "description": "外孙女，十九岁，大学生。"}),
            json!({"id": "cat", "name": "", "description": "一只橘猫，胖，爱睡觉，常趴在柜台上晒太阳的那种。"}),
        ];
        let shot = json!({"subject_action": "修表匠把怀表举到灯下。", "start_state": "", "end_state": "", "dialogue": [{"speaker": "girl", "line": "还能走吗？"}]});
        assert_eq!(present(&shot, &chars), vec![0, 1]);
        let insert = json!({"subject_action": "怀表的秒针跳动。", "dialogue": []});
        assert!(present(&insert, &chars).is_empty());
        // The storyboard calls 陆小满 by her given name.
        let given = vec![json!({"id": "lu_xiaoman", "name": "陆小满", "description": "三十二岁，齐耳短发。"})];
        assert_eq!(present(&json!({"subject_action": "小满拉开抽屉。"}), &given), vec![0]);
        assert_eq!(name_forms("小禾"), vec!["小禾".to_string()]);
        assert_eq!(name_forms("Ann"), vec!["Ann".to_string()]);
    }

    #[test]
    fn storyboards_become_clips_per_beat_fitted_to_the_target() {
        let sh = |id: &str, beat: &str, d: f64| json!({"shot_id": id, "beat_id": beat, "duration": d});
        // 50 s of shots for a 30 s target; B02 alone would be too short and joins B01.
        let shots = vec![sh("S1", "B01", 5.0), sh("S2", "B01", 5.0), sh("S3", "B02", 5.0), sh("S4", "B03", 10.0), sh("S5", "B03", 10.0), sh("S6", "B04", 15.0)];
        let (c, scale) = clips(&shots, 30.0);
        assert!((scale - 0.6).abs() < 1e-9);
        let got: Vec<(String, u64, usize)> = c.iter().map(|x| (x.beat.clone(), x.seconds, x.shots.len())).collect();
        assert_eq!(got, vec![("B01+B02".into(), 9, 3), ("B03".into(), 12, 2), ("B04".into(), 9, 1)]);
        assert_eq!(c[1].lengths, vec![6.0, 6.0]);
        // Within 10% of the target nothing is scaled; a long beat is split.
        let long = [sh("S1", "B01", 10.0), sh("S2", "B01", 10.0), sh("S3", "B01", 10.0)];
        let (c, scale) = clips(&long, 30.0);
        assert_eq!((scale, c.len(), c[0].seconds), (1.0, 3, 10));
        assert_eq!(event("00:05—00:09，小满拉开抽屉。"), "小满拉开抽屉。");
        assert_eq!(event("小满拉开抽屉，看见怀表。"), "小满拉开抽屉，看见怀表。");
    }

    #[test]
    fn requests_and_seeds() {
        assert_eq!(clause(" 黎明前。"), "黎明前");
        assert_eq!(safe("SC01/镜头"), "SC01___");
        assert_eq!(seed(7, "a"), seed(7, "a"));
        assert_ne!(seed(7, "a"), seed(7, "b"));
        assert!(seed(7, "a") < 1 << 31);
        assert_eq!(shot_size("MCU"), "中近景（MCU）");
        assert_eq!(picture_kind(&[0x89, b'P', b'N', b'G', 0]).1, "png");
    }
}
