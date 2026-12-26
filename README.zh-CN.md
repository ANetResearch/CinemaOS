<p align="center">
  <img src="docs/_static/readme/banner.jpg" alt="CinemaOS：多个虚拟机位覆盖同一场景，随后进入剪辑时间轴并形成成片" width="100%" />
</p>

<p align="center">
  <a href="docs/topics/cinema-9b.rst"><img src="https://img.shields.io/badge/Cinema--9B-V0.2-0b1f3a" alt="Cinema-9B V0.2" /></a>
  <a href="docs/topics/cinema-ir.rst"><img src="https://img.shields.io/badge/protocol-cinema9b%2Fv0.2-0b1f3a" alt="协议 cinema9b/v0.2" /></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-2021-0b1f3a?logo=rust" alt="Rust 2021" /></a>
  <a href="cinema-model/requirements.txt"><img src="https://img.shields.io/badge/PyTorch-2.14-0b1f3a?logo=pytorch" alt="PyTorch 2.14" /></a>
  <a href="docs/index.rst"><img src="https://img.shields.io/badge/docs-Sphinx-0b1f3a" alt="文档" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-ANet_Open_Source-0b1f3a" alt="许可证：ANet Open Source License" /></a>
</p>

<p align="center">
  <b><a href="docs/index.rst">文档</a></b> |
  <b><a href="docs/topics/usage.rst">使用 Cinema-9B</a></b> |
  <b><a href="docs/topics/forge.rst">Cinema Forge</a></b> |
  <b><a href="docs/topics/v02-record.rst">训练记录</a></b> |
  <b><a href="docs/roadmap.rst">路线图</a></b>
</p>

<p align="right"><a href="./README.md" hreflang="en">English</a> | <strong>简体中文</strong></p>

# CinemaOS

**开源的自主电影制作系统。** CinemaOS 不训练更大的视频模型，而是像电影摄制组那样指挥现有的生成模型（视频、图像、音乐与语音）工作：推敲剧本与资产；为每个叙事事件安排多个机位、多条 Take；以视觉语言模型标注样片；按音乐结构剪辑；发现缺口时要求补拍；最后完成画面与声音的后期。

外部大模型担任总导演；制作规划模型 **Cinema-9B**（基于 Qwen3.5-9B）担任摄影指导、技术导演、分镜师、剪辑顾问与生成模型专家，把每一项请求转换为经过校验的结构化制作配方。每一次制作决策都被记录下来，Cinema-9B 从这些记录中持续学习。

## 最新进展

- **2026-12-25** 推理平台 kLLM 已支持 Cinema-9B：基座常驻，适配器按请求选择。Forge 的评测改经由 kLLM 执行：同样的 751 条提示，卡时约为原来的十分之一，结果一致（V0.2 通过率 96.7%，原方式 96.0%）。
- **2026-12-25** Cinema-9B V0.2：十二项任务共 36,913 条训练样本，包含来自真实制作的提示词。在 751 条固定留出样本上，校验通过率由 85.9% 提升至 96.0%，制作规划由 41.7% 提升至 91.7%。Cinema Forge 新增 Model test 页面，可试用任意适配器与检查点。
- **2026-12-24** Cinema-9B V0.1 完成训练与评测；Rust 训练控制台 Cinema Forge 发布。
- **2026-12-24** 设计文档发布：总体架构、Cinema IR、电影语法、剪辑室、声音、运行时与 Cinema-9B 设计原文。

## 适用场景

- 需要以完整的制作流程产出影片，而不是生成孤立的片段；
- 需要为每个事件安排多个机位与多条素材，并对素材进行系统的审看；
- 需要以一套制作协议统一调度多个模型家族与 LoRA；
- 需要可追溯的决策、不可变的素材与带版本的剪辑；
- 能够投入大量离线算力，以质量优先于速度。

CinemaOS 不面向实时生成，也不面向只需要单个片段的请求；这类需求直接使用生成模型更为合适。

## 主要结果

Cinema-9B，覆盖全部十二项任务的 751 条固定留出样本，贪心解码，由 Cinema Validator 评分。

| 指标 | V0.1 | V0.2 |
|:--|--:|--:|
| 校验通过率（全部任务） | 85.9% | **96.0%** |
| JSON 有效率 | 90.8% | **98.4%** |
| 每条输出的校验错误数 | 0.10 | **0.05** |
| 基于真实专业提示词的提示词工程（C01）通过率 | 75.0% | **97.5%** |
| MiniMax H3 提示词工程（C01）通过率 | 96.0% | **100%** |
| 制作规划（C12）JSON 有效率 | 49.2% | **98.3%** |
| 制作规划（C12）通过率 | 41.7% | **91.7%** |
| 模型组合（C11）基础模型与教师一致率 | 0.85 | **0.88** |

生成到 12,288 个标记上限仍未闭合的输出由 69 条降至 11 条，仍是主要的失败类型，集中在剧本写作（C02）与制作规划（C12）。通过率衡量的是配方是否完整、一致、可执行，不衡量成片的电影质量；后者另行评估。各任务结果见 **[V0.2 训练记录](docs/topics/v02-record.rst)**。

## 工作方式

多数生成系统把一条提示词映射为一个片段。CinemaOS 位于**生成模型之上**：规划覆盖方案，生成多条素材，由剪辑决定哪些画面进入银幕；剪辑发现缺口时，返回制作环节补拍。

<p align="center">
  <img src="docs/_static/readme/coverage.jpg" alt="一份简报展开为多个机位的画面，选中的素材按音乐剪辑" width="90%" />
</p>

<p align="center">
  <img src="docs/_static/readme/architecture.zh-CN.svg" alt="CinemaOS 总体架构：规划、制作、剪辑与学习的闭环" width="100%" />
</p>

**[总体架构 →](docs/intro/architecture.rst)**

### 核心能力

| 能力 | 作用 | 意义 |
|:--|:--|:--|
| [**制作规划**](docs/topics/cinema-9b.rst) | Cinema-9B 把总导演的请求转换为十二类经过校验的制作配方 | 把创作意图与各模型、各 LoRA 的技术要求分开 |
| [**Cinema IR**](docs/topics/cinema-ir.rst) | 与生成模型无关的制作协议；各家族编译器产出提示词、参考与工作流 | 制作逻辑不依赖任何单一模型家族 |
| [**覆盖与样片**](docs/topics/coverage.rst) | 为每个事件规划机位与素材；VLM 标注可用区间、动作与缺陷 | 剪辑有真实的备选，缺口转化为补拍指令 |
| [**三条时间轴**](docs/topics/timelines.rst) | 故事、制作、剪辑三条时间轴相互独立；素材不可变；每一版剪辑都有版本 | 修改不会破坏原始素材与此前的剪辑 |
| [**可执行的电影语法**](docs/topics/cinematic-grammar.rst) | 正反打、反应剪辑、动作剪辑、J-cut、L-cut 以适用条件与剪辑点规则编码 | 剪辑决策遵循成熟的电影语言 |
| [**音乐驱动剪辑**](docs/topics/musicmap.rst) | Music Map 与多维能量曲线决定剪辑密度与剪辑点 | 画面与声音作为同一个结构构建 |
| [**Cinema Forge**](docs/topics/forge.rst) | 以教师模型构建数据集，多卡训练 LoRA，评测检查点并交互试用 | 每个模型版本可复现、可度量 |

### 实现状态

| 组成部分 | 状态 |
|:--|:--|
| 设计：架构、协议、电影语法、剪辑、声音、运行时 | 已完成 |
| Cinema IR：校验器、H3 渲染、确定性解析与编译 | 已实现 |
| 数据集构建：教师示范、修复、反向构造、评审 | 已实现 |
| Cinema Forge：数据、训练、评测与模型试用的网页界面与接口 | 已实现 |
| Cinema-9B | V0.2 已完成训练与评测 |
| 制作管线（里程碑 M0–M5） | 进行中 |

## Cinema-9B

Cinema-9B 是制作规划模型，不是对话模型。每次请求指定一项任务并携带一个 JSON 输入；模型只输出一个 JSON 对象，经校验与编译后才进入生成环节。

| | 任务 | 输出 |
|:--|:--|:--|
| C01 | Prompt Engineering | 各模型家族方言的提示词，包括 MiniMax H3 六段式 |
| C02 | Screenwriting | 场景剧本：动作、台词与节奏 |
| C03 | Storyboarding | 镜头序列：景别、机位与时长 |
| C04 | Visual Composition | 主体位置、视线、前后景与画面平衡 |
| C05 | Blocking | 人物位置、移动路径、视线目标与时间点 |
| C06 | Cinematography | 镜头、焦段、运动与布光 |
| C07 | Continuity | 跨镜头的服装、道具、方向与光线一致性 |
| C08 | Editorial Planning | 剪辑点、转场与节奏 |
| C09 | Audio Direction | 对白、拟音、环境声与音乐 |
| C10 | Director Review | 问题清单与修改意见 |
| C11 | Model Composition | 从候选集合中选择基础模型、模式与 LoRA 组合，并说明拒绝理由 |
| C12 | Production Planning | 由阶段、镜头与配方组成的完整制作计划，编译为执行图 |

| 项目 | 内容 |
|:--|:--|
| 基座 | Qwen3.5-9B（Gated DeltaNet 与全注意力按 3:1 交替），BF16 |
| 适配方式 | LoRA，秩 64，alpha 128，作用于注意力、线性注意力与 MLP 投影 |
| V0.2 数据 | 训练 36,913 条，留出 1,408 条；教师示范，经修复与评审 |
| V0.2 训练 | 六张计算卡，1,230 步；留出集损失 1.690 → 0.937 |
| 上下文 | 输入最长约 19,000 个标记，输出最长约 12,000 个标记 |
| 获取方式 | 权重、适配器与检查点不开源；授权联系 hi@anet0.com |

## 快速开始

### 1. 构建 Cinema Forge

```sh
git clone https://github.com/ANetResearch/CinemaOS.git
cd CinemaOS
cargo build --release -p cinema-forge
```

### 2. 准备 Python 环境

训练、评测与测试服务由 Forge 以 Python 子进程启动。

```sh
python3 -m venv .venv
.venv/bin/pip install -r cinema-model/requirements.txt
```

### 3. 配置与启动

```sh
cp deploy/forge.example.toml forge.toml
# 修改 data_dir、python、base_model、计算卡列表与教师模型地址。
# 密钥只写入权限为 0600 的密钥文件，不写入 forge.toml：
#   FORGE_ACCESS_KEY=...   TEACHER_API_KEY=...

./target/release/cinema-forge --config forge.toml scan       # 扫描本地基础模型
./target/release/cinema-forge --config forge.toml registry   # 构建模型与 LoRA 注册库
./target/release/cinema-forge --config forge.toml serve      # 在 28100 端口启动网页界面与接口
```

网页界面覆盖注册库、数据集、训练、评测与模型试用；每个页面在 `/api/v1` 下都有对应的接口。

### 4. 试用模型

打开 **Model test**，选择基座、适配器或检查点（自行训练的，或经授权获得的 Cinema-9B），运行一条留出样本或自行组织请求。页面实时显示输出，给出首个标记时间、解码速度与每分钟标记数，并检查结果：JSON 解析、校验错误与警告、字段结构以及渲染后的提示词。

<p align="center">
  <img src="docs/_static/readme/forge-model-test.png" alt="Cinema Forge 的 Model test 页面：MiniMax H3 请求、实时速度与流式输出" width="90%" />
</p>

## 调用 Cinema-9B

一次请求由两条消息组成：固定的系统提示（`cinema_ir::SYSTEM_PROMPT`）与由 `cinema_ir::user_message(task, &input)` 生成的用户消息。通过 OpenAI 兼容端点调用：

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

结果随后经过 `cinema_ir::validate::validate`；C01、C11 与 C12 的输出再分别经过 H3 渲染、`compile::resolve_selection` 与执行图编译。推理平台 kLLM 以这种方式提供 Cinema-9B：基座常驻，适配器由 `model` 字段选择；Forge 的评测通过 `[inference]` 配置使用它，Forge 的测试接口（`POST /api/v1/test/runs`）仍可用于交互试用。Cinema-9B 本身仅经授权提供（hi@anet0.com）。请求字段、任务输入、后续处理与部署规格见 **[使用 Cinema-9B](docs/topics/usage.rst)**。

## 仓库结构

| 路径 | 内容 |
|:--|:--|
| [`cinema-ir/`](cinema-ir) | Rust 库：协议类型、Cinema Validator、H3 渲染、确定性解析与编译 |
| [`cinema-forge/`](cinema-forge) | Rust 服务：网页界面与接口、数据集构建、任务调度、评测、模型试用 |
| [`cinema-studio/`](cinema-studio) | Rust 工具：经由 Cinema-9B、媒体服务与 FFmpeg，由简报产出短片 |
| [`cinema-model/`](cinema-model) | Python：LoRA 监督微调、批量生成、测试服务 |
| [`cinema-datasets/`](cinema-datasets) | C01–C12 的教师模板与种子词表 |
| [`cinema-registry/`](cinema-registry) | 模型家族描述与注册规则 |
| [`deploy/`](deploy) | 配置示例 |
| [`docs/`](docs) | Sphinx 文档与设计原文 |

## 文档

文档以中文撰写，使用 Sphinx 与 Read the Docs 主题：

```sh
pip install -r docs/requirements.txt
sphinx-build -b html docs docs/_build/html
```

| 入口 | |
|:--|:--|
| [概述](docs/intro/overview.rst)与[总体架构](docs/intro/architecture.rst) | CinemaOS 是什么，各部分如何衔接 |
| [Cinema-9B](docs/topics/cinema-9b.rst) 与 [Cinema IR](docs/topics/cinema-ir.rst) | 任务协议、校验与编译 |
| [使用 Cinema-9B](docs/topics/usage.rst) | 请求格式、解码与输出上限、任务输入、后续处理与部署规格 |
| [制作工具](docs/topics/studio.rst) | 从简报到成片：剧本、分镜、参考图、片段与制作记录 |
| [Cinema Forge](docs/topics/forge.rst) | 控制台、接口、数据、训练、评测与模型试用 |
| [V0.2](docs/topics/v02-record.rst) 与 [V0.1](docs/topics/v01-record.rst) 训练记录 | 数据、配置、评测与已知局限 |
| [V0.3 训练数据](docs/topics/v03-data.rst) | 下一版本数据的来源、筛选、撰写与构成 |
| [设计原文](docs/proposal/index.rst) | CinemaOS 与 Cinema-9B 的原始设计文档 |

## 路线图

| 轨道 | 路径 |
|:--|:--|
| 制作系统 | M0 基础设施 → M1 开发与预演 → M2 拍摄与样片 → M3 剪辑室 → M4 完成 → M5 经验与策略 |
| Cinema-9B | 监督微调（当前） → Production Heads → 组合学习 → 联合策略训练 → 持续学习 |

第一代的验收任务是从简报到交付包全程自动完成一部 60～90 秒的短片。详见 **[路线图](docs/roadmap.rst)**。

## 参与贡献

欢迎提交 Issue 与 Pull Request。涉及设计的修改，请从 [`docs/`](docs) 中的相应章节与[设计原文](docs/proposal/index.rst)出发，说明修改与原设计的关系。

## 许可证

CinemaOS 的源代码与文档以 [ANet Open Source License](LICENSE)（在 Apache License 2.0 基础上附加条件）发布：允许商业使用，包括集成到自己的产品中、在自己的基础设施上运行；以多租户托管服务的形式向他人提供 CinemaOS 制作服务，须取得商业许可。Cinema-9B（权重、适配器与检查点）及其训练与评测数据不开源。商业许可与模型授权请联系 hi@anet0.com。

## 致谢

CinemaOS 基于 [Qwen3.5](https://github.com/QwenLM)、[PyTorch](https://pytorch.org)、[Transformers](https://github.com/huggingface/transformers)、[PEFT](https://github.com/huggingface/peft)、[flash-linear-attention](https://github.com/fla-org/flash-linear-attention) 与 [axum](https://github.com/tokio-rs/axum) 构建。
