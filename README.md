<p align="center">
  <img src="docs/_static/readme/banner.jpg" alt="CinemaOS: virtual cameras covering a single scene, followed by an edit timeline and the finished film strip" width="100%" />
</p>

<p align="center">
  <a href="docs/topics/cinema-9b.rst"><img src="https://img.shields.io/badge/Cinema--9B-V0.2-0b1f3a" alt="Cinema-9B V0.2" /></a>
  <a href="docs/topics/cinema-ir.rst"><img src="https://img.shields.io/badge/protocol-cinema9b%2Fv0.2-0b1f3a" alt="Protocol cinema9b/v0.2" /></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-2021-0b1f3a?logo=rust" alt="Rust 2021" /></a>
  <a href="cinema-model/requirements.txt"><img src="https://img.shields.io/badge/PyTorch-2.14-0b1f3a?logo=pytorch" alt="PyTorch 2.14" /></a>
  <a href="docs/index.rst"><img src="https://img.shields.io/badge/docs-Sphinx-0b1f3a" alt="Documentation" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-ANet_Open_Source-0b1f3a" alt="License: ANet Open Source License" /></a>
</p>

<p align="center">
  <b><a href="docs/index.rst">Documentation</a></b> |
  <b><a href="docs/topics/usage.rst">Using Cinema-9B</a></b> |
  <b><a href="docs/topics/forge.rst">Cinema Forge</a></b> |
  <b><a href="docs/topics/v02-record.rst">Training records</a></b> |
  <b><a href="docs/roadmap.rst">Roadmap</a></b>
</p>

<p align="right"><strong>English</strong> | <a href="./README.zh-CN.md" hreflang="zh-CN">简体中文</a></p>

# CinemaOS

**The open-source production system for autonomous filmmaking.** CinemaOS does not train a larger video model. It directs the generative models that already exist (video, image, music and speech) the way a film crew works: it develops the script and assets, covers every narrative event with several camera setups and several takes, logs the dailies with a vision-language model, cuts to the structure of the music, detects gaps and orders reshoots, and finishes picture and sound.

An external large model acts as the director. **Cinema-9B**, a production-planning model built on Qwen3.5-9B, acts as cinematographer, technical director, storyboard artist, editorial adviser and generative-model expert. It turns each request into a structured, validated production recipe. Every decision is recorded, and Cinema-9B is trained continually on those records.

## Latest news

- **2026-12-25** Cinema-9B is served by the kLLM inference platform, with the base model resident and adapters selected per request. Forge evaluations now run through it: the same 751 prompts in about one tenth of the GPU time, with matching scores (V0.2: 96.7% against 96.0%).
- **2026-12-25** Cinema-9B V0.2: 36,913 training samples across twelve tasks, including prompts from real production use. On 751 fixed held-out prompts the validator pass rate rose from 85.9% to 96.0%, and production planning from 41.7% to 91.7%. Cinema Forge gained a Model test page for trying any adapter or checkpoint.
- **2026-12-24** Cinema-9B V0.1 trained and evaluated. Cinema Forge, the Rust training console, released.
- **2026-12-24** Design documentation published: architecture, Cinema IR, cinematic grammar, the editing room, audio, the runtime and the Cinema-9B proposal.

## When to use CinemaOS

- You want to produce a film through a production process, not to generate isolated clips.
- You need several camera setups and takes for each event, followed by systematic review of the footage.
- You want one production protocol across many model families and LoRA adapters.
- You need traceable decisions, immutable footage and versioned cuts.
- You are prepared to spend substantial offline compute where quality takes precedence over speed.

CinemaOS is not designed for real-time generation or for requests that need only a single clip; a generative model used directly is the better tool there.

## Key results

Cinema-9B on a fixed set of 751 held-out prompts across all twelve tasks, greedy decoding, scored by Cinema Validator.

| Metric | V0.1 | V0.2 |
|:--|--:|--:|
| Validator pass rate, all tasks | 85.9% | **96.0%** |
| Valid JSON | 90.8% | **98.4%** |
| Validation errors per output | 0.10 | **0.05** |
| Prompt engineering from real production prompts (C01), pass rate | 75.0% | **97.5%** |
| MiniMax H3 prompt engineering (C01), pass rate | 96.0% | **100%** |
| Production planning (C12), valid JSON | 49.2% | **98.3%** |
| Production planning (C12), pass rate | 41.7% | **91.7%** |
| Model composition (C11), base model agrees with the teacher | 0.85 | **0.88** |

Outputs that loop until the 12,288-token limit fell from 69 to 11 and remain the main failure, mostly in screenwriting (C02) and production planning (C12). The pass rate measures whether a recipe is complete, consistent and executable; it does not measure the cinematic quality of the finished film, which is assessed separately. Per-task results: **[V0.2 training record](docs/topics/v02-record.rst)**.

## What CinemaOS does

Most generative systems map one prompt to one clip. CinemaOS sits **above the generative models**: it plans coverage, generates many takes, lets the edit decide what reaches the screen and returns to production when the edit finds a gap.

<p align="center">
  <img src="docs/_static/readme/coverage.jpg" alt="One brief becomes a grid of camera angles; selected takes are cut to the music" width="90%" />
</p>

<p align="center">
  <img src="docs/_static/readme/architecture.svg" alt="CinemaOS architecture: planning, production, and the editing and learning loop" width="100%" />
</p>

**[Architecture in detail →](docs/intro/architecture.rst)**

### Core capabilities

| Capability | What it does | Why it matters |
|:--|:--|:--|
| [**Production planning**](docs/topics/cinema-9b.rst) | Cinema-9B turns directorial requests into validated production recipes across twelve tasks | Separates creative intent from the technical demands of each model and LoRA |
| [**Cinema IR**](docs/topics/cinema-ir.rst) | A model-agnostic production protocol; per-family compilers produce prompts, references and workflows | Production logic stays independent of any single model family |
| [**Coverage and dailies**](docs/topics/coverage.rst) | Plans setups and takes per event; a VLM logs usable ranges, actions and defects | The edit has real alternatives, and gaps become reshoot orders |
| [**Three timelines**](docs/topics/timelines.rst) | Story, production and editorial timelines are independent; footage is immutable; every cut is versioned | Revisions never destroy source material or earlier cuts |
| [**Executable cinematic grammar**](docs/topics/cinematic-grammar.rst) | Shot/reverse-shot, reaction cuts, match on action, J-cuts and L-cuts as rules with conditions and cut points | Editing decisions follow established film language |
| [**Music-driven editing**](docs/topics/musicmap.rst) | A music map and multi-dimensional energy curves set cut density and cut points | Picture and sound are built as one structure |
| [**Cinema Forge**](docs/topics/forge.rst) | Builds datasets with a teacher model, trains LoRA on several GPUs, evaluates checkpoints and tests them interactively | Every model version is reproducible and measured |

### Status

| Component | State |
|:--|:--|
| Design: architecture, protocol, grammar, editing, audio, runtime | Complete |
| Cinema IR: validator, H3 renderer, deterministic resolution and compilation | Implemented |
| Dataset builder: teacher demonstrations, repair, reverse construction, judging | Implemented |
| Cinema Forge: web console and API for data, training, evaluation and model testing | Implemented |
| Cinema-9B | V0.2 trained and evaluated |
| Production pipeline (milestones M0–M5) | In progress |

## Cinema-9B

Cinema-9B is a planning model, not a chat model. Each request names one task and carries one JSON input; the model answers with one JSON object, which is validated and compiled before anything is generated.

| | Task | Output |
|:--|:--|:--|
| C01 | Prompt Engineering | Prompts in each family's dialect, including the six-part MiniMax H3 format |
| C02 | Screenwriting | Scene script: action, dialogue and pacing |
| C03 | Storyboarding | Shot sequence with sizes, angles and durations |
| C04 | Visual Composition | Subject placement, eyelines, depth and balance |
| C05 | Blocking | Positions, paths, eyeline targets and timing |
| C06 | Cinematography | Lenses, focal lengths, camera movement and lighting |
| C07 | Continuity | Wardrobe, props, screen direction and light across shots |
| C08 | Editorial Planning | Cut points, transitions and rhythm |
| C09 | Audio Direction | Dialogue, Foley, ambience and music |
| C10 | Director Review | Issues and revision notes |
| C11 | Model Composition | Base model, mode and LoRA set chosen from candidates, with reasons for rejections |
| C12 | Production Planning | Complete plan of stages, shots and recipes, compiled into an execution graph |

| Specification | Value |
|:--|:--|
| Base model | Qwen3.5-9B (Gated DeltaNet and full attention, 3:1), BF16 |
| Adaptation | LoRA, rank 64, alpha 128, on the attention, linear-attention and MLP projections |
| V0.2 data | 36,913 training and 1,408 held-out samples; teacher demonstrations with repair and judging |
| V0.2 training | Six GPUs, 1,230 steps; held-out loss 1.690 → 0.937 |
| Context | Inputs up to about 19,000 tokens, outputs up to about 12,000 tokens |
| Availability | Weights, adapters and checkpoints are not open source; authorization: hi@anet0.com |

## Quick start

### 1. Build Cinema Forge

```sh
git clone https://github.com/ANetResearch/CinemaOS.git
cd CinemaOS
cargo build --release -p cinema-forge
```

### 2. Prepare the Python environment

Training, evaluation and the test server run as Python subprocesses of Forge.

```sh
python3 -m venv .venv
.venv/bin/pip install -r cinema-model/requirements.txt
```

### 3. Configure and start

```sh
cp deploy/forge.example.toml forge.toml
# Edit data_dir, python, base_model, the GPU list and the teacher endpoint.
# Keys go in the secrets file (mode 0600), never in forge.toml:
#   FORGE_ACCESS_KEY=...   TEACHER_API_KEY=...

./target/release/cinema-forge --config forge.toml scan       # list local base models
./target/release/cinema-forge --config forge.toml registry   # build the model and LoRA registry
./target/release/cinema-forge --config forge.toml serve      # console and API on port 28100
```

The console covers the registry, datasets, training, evaluation and model testing; every page has an equivalent endpoint under `/api/v1`.

### 4. Try a model

Open **Model test**, choose the base model, an adapter or a checkpoint (one you trained, or an authorized Cinema-9B release), and run a held-out sample or compose a request. The page streams the output and reports time to first token, decode speed and tokens per minute, then checks the result: JSON parsing, validator errors and warnings, field structure and the rendered prompt.

<p align="center">
  <img src="docs/_static/readme/forge-model-test.png" alt="Cinema Forge Model test page: a composed MiniMax H3 request, live speed and the streamed output" width="90%" />
</p>

## Calling Cinema-9B

A request is two messages: the fixed system prompt (`cinema_ir::SYSTEM_PROMPT`) and a user message built by `cinema_ir::user_message(task, &input)`. Served through an OpenAI-compatible endpoint:

```python
from openai import OpenAI

client = OpenAI(base_url="http://<inference-platform>/v1", api_key="<key>")
reply = client.chat.completions.create(
    model="cinema9b-v0.2",
    messages=[
        {"role": "system", "content": SYSTEM_PROMPT},
        {"role": "user", "content": user_message("C01", request)},
    ],
    temperature=0,
    max_tokens=12000,
    extra_body={"chat_template_kwargs": {"enable_thinking": False}},
)
recipe = reply.choices[0].message.content   # one JSON object
```

The result then goes through `cinema_ir::validate::validate`; C01, C11 and C12 outputs continue through the H3 renderer, `compile::resolve_selection` and the execution-graph compiler. The kLLM inference platform serves Cinema-9B this way, with the base model resident and each adapter selected by `model`; Forge evaluations use it through the `[inference]` setting, and the Forge test API (`POST /api/v1/test/runs`) remains available for interactive tests. Cinema-9B itself is available by authorization only (hi@anet0.com). Request fields, task inputs, post-processing and deployment requirements are in **[Using Cinema-9B](docs/topics/usage.rst)**.

## Repository layout

| Path | Contents |
|:--|:--|
| [`cinema-ir/`](cinema-ir) | Rust library: protocol types, Cinema Validator, H3 renderer, deterministic resolution and compilation |
| [`cinema-forge/`](cinema-forge) | Rust service: web console and API, dataset builder, job scheduling, evaluation, model testing |
| [`cinema-studio/`](cinema-studio) | Rust tool: produces a short film from a brief through Cinema-9B, the media service and FFmpeg |
| [`cinema-model/`](cinema-model) | Python: LoRA supervised fine-tuning, batch generation, test server |
| [`cinema-datasets/`](cinema-datasets) | Teacher templates for C01–C12 and seed vocabularies |
| [`cinema-registry/`](cinema-registry) | Model family descriptors and registry rules |
| [`deploy/`](deploy) | Example configuration |
| [`docs/`](docs) | Sphinx documentation and the original proposals |

## Documentation

The documentation is written in Chinese with Sphinx and the Read the Docs theme.

```sh
pip install -r docs/requirements.txt
sphinx-build -b html docs docs/_build/html
```

| Start here | |
|:--|:--|
| [Overview](docs/intro/overview.rst) and [architecture](docs/intro/architecture.rst) | What CinemaOS is and how the parts connect |
| [Cinema-9B](docs/topics/cinema-9b.rst) and [Cinema IR](docs/topics/cinema-ir.rst) | Task protocol, validation and compilation |
| [Using Cinema-9B](docs/topics/usage.rst) | Request format, decoding and output caps, task inputs, post-processing, deployment requirements |
| [Production tool](docs/topics/studio.rst) | From brief to film: script, storyboard, reference pictures, clips and the production record |
| [Cinema Forge](docs/topics/forge.rst) | Console, API, data, training, evaluation and model testing |
| [V0.2](docs/topics/v02-record.rst) and [V0.1](docs/topics/v01-record.rst) training records | Data, configuration, evaluation and known limits |
| [V0.3 training data](docs/topics/v03-data.rst) | Sources, screening, authoring and composition of the next version's data |
| [Proposals](docs/proposal/index.rst) | The original CinemaOS and Cinema-9B design documents |

## Roadmap

| Track | Path |
|:--|:--|
| Production system | M0 infrastructure → M1 development and previs → M2 shooting and dailies → M3 editing room → M4 finishing → M5 experience and policy |
| Cinema-9B | Supervised fine-tuning (current) → production heads → composition learning → joint policy training → continual learning |

The first-generation acceptance task is a fully automated 60–90 second short film, from brief to delivery package. Details: **[Roadmap](docs/roadmap.rst)**.

## Contributing

Issues and pull requests are welcome. For design changes, start from the relevant chapter under [`docs/`](docs) and the original [proposals](docs/proposal/index.rst), and describe the change against them.

## License

The CinemaOS source code and documentation are released under the [ANet Open Source License](LICENSE), a modified Apache License 2.0. Commercial use is permitted, including inside your own products and on your own infrastructure; operating CinemaOS as a multi-tenant hosted production service requires a commercial license. Cinema-9B (weights, adapters and checkpoints) and the datasets used to train and evaluate it are not open source. For a commercial license or model authorization, contact hi@anet0.com.

## Acknowledgements

CinemaOS builds on [Qwen3.5](https://github.com/QwenLM), [PyTorch](https://pytorch.org), [Transformers](https://github.com/huggingface/transformers), [PEFT](https://github.com/huggingface/peft), [flash-linear-attention](https://github.com/fla-org/flash-linear-attention) and [axum](https://github.com/tokio-rs/axum).
