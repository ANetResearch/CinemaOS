# Cinema-9B 设计原文

> 本文为项目负责人于 2026-12-24 确定的 Cinema-9B 设计原文，原样收录，作为调度模型的设计依据。正文各章据此展开，见“Cinema-9B”一节。

现在可以正式定义我们要训练的这个模型了。

它不是一个单纯的 LoRA Router，也不是一个通用导演 LLM，而应该是一个 **面向生成式视觉媒体的多模态制作规划模型（Multimodal Production Planner）**。

基础模型正式确定为 **Qwen3.5-9B BF16**，保留其原生多模态输入和语言生成能力，同时增加我们自己的组合预测、连续参数预测和工具选择能力。Qwen3.5-9B 原生支持文本、图片、视频交错输入，适合这个任务。

[image](https://www.google.com/s2/favicons?domain=https://huggingface.co\&sz=32)

Hugging Face+1



暂时沿用 **Cinema-9B** 这个名字。

我希望它最终能够做到：

> 将用户不专业、不完整的自然语言创作需求，转换成专业、完整、结构化、可执行、可反复优化的影视制作工程。

外部 GPT、DeepSeek、Claude 等模型作为总导演，Cinema-9B 作为经过专项训练的摄影指导、技术导演、分镜师、剪辑顾问和生成模型专家。

# **一、正式定义 Cinema-9B 的能力体系**

在你提出的七项能力基础上，我建议扩展为十二项。所有能力都应该具有独立的输入输出协议，可以单独调用，也可以串联运行。

| 能力模块                      | 输入         | 结构化输出             |
| ------------------------- | ---------- | ----------------- |
| C01 · Prompt Engineering  | 自然语言、参考素材  | 不同底模专用的专业 Prompt  |
| C02 · Screenwriting       | 创意、故事梗概    | 剧本、场景、人物、对白、叙事事件  |
| C03 · Storyboarding       | 剧本、场景资产    | 分镜脚本、景别、机位、时长     |
| C04 · Visual Composition  | 参考图片、视觉要求  | 构图、光影、色彩、焦段、景深    |
| C05 · Blocking            | 场景、人物、动作   | 人物站位、动线、视线及运动轨迹   |
| C06 · Cinematography      | 分镜、情绪、场景   | 摄影机位置、运镜、镜头覆盖     |
| C07 · Continuity          | 多镜头、人物及道具  | 连贯性约束、状态变化、资产锁定   |
| C08 · Editorial Planning  | 视频素材、剧本、音乐 | 剪辑点、镜头顺序、转场及补拍建议  |
| C09 · Audio Direction     | 剧情、画面、音频分析 | 情绪曲线、音乐结构、音效和对白计划 |
| C10 · Director Review     | 剧本、分镜或成片   | 导演评价、问题定位、优化指令    |
| C11 · Model Composition   | 创作需求、模型池   | 模型选型、LoRA组合、连续权重  |
| C12 · Production Planning | 以上所有信息     | 完整的可执行制作工作流       |

其中 C11 和 C12 应该作为重点自研方向；其他能力为它们提供高质量的创作上下文。

# **二、模型总体架构：生成式能力与判别式能力并存**

不是简单在 Qwen 上增加一个 Jev 分类头，也不是让 Qwen 把所有参数都通过 JSON 文本生成出来。

我建议采用 **Generative + Discriminative Hybrid Architecture**。

**Natural Language**

用户自然语言

**Reference Media**

图片及视频参考

**Production Context**

剧本、分镜、历史素材

**Capability Registry**

模型、LoRA、工具画像

# **Qwen3.5-9B**

Multimodal Shared Backbone

Vision Encoder + Language Representation

**Generative Head**

自回归语言生成

专业视觉 Prompt

剧本及分镜脚本

构图及动线描述

导演评价

结构化工作流计划

**Production Heads**

非自回归专项预测

生成模型选型

LoRA 检索与组合

连续权重预测

生成参数预测

工具及工作流排序

**Cinema Production IR**

统一、结构化的影视制作中间表示

**Workflow Compiler & Validator**

转换、兼容性检查、参数校验、任务拆分

H3

FLUX

LTX

ComfyUI

Audio

FFmpeg

这个架构有两个优势：

第一，保留了语言模型生成复杂专业描述的能力，例如你给出的 H3 六段式 Prompt。

第二，可以针对具体技术决策训练专门的 Head，不需要让模型每次都生成大量 Token 来决定 LoRA 权重、采样步数或者底模选择。

最核心的设计是中间的 **Cinema Production IR**。它决定了整个系统能否真正支持自动化生产。

# **三、最重要的设计：Cinema Production IR**

我建议不要让 Cinema-9B 直接输出某个 ComfyUI Workflow JSON，也不要把 H3 的提示词格式作为整个模型的唯一输出格式。

而是建立一套类似编译器中间表示的 **Cinema IR（Intermediate Representation）**。

因为 H3、FLUX、LTX、Qwen-Image、未来的视频生成模型，都会有不同的提示词格式、参考素材机制和生成参数。

我们需要一套与模型无关的影视制作语言。

用户自然语言 + 参考素材

Cinema-9B

## **Cinema IR**

统一描述人物、场景、表演、摄影、时间轴及技术参数

H3 Compiler

FLUX Compiler

LTX Compiler

Other Compiler

同一份创作计划可以由不同生成模型执行

建议 Cinema IR 包含以下十二个顶层模块。

```plaintext
CinemaIR
├── metadata
├── creative_intent
├── story
├── asset_bible
├── visual_bible
├── scenes
├── blocking
├── shot_plan
├── production_recipes
├── editorial_timeline
├── audio_timeline
└── execution_graph
```

这里有一个重要原则：人物、道具、场景资产不能在每个 Prompt 中重新定义，而应该建立统一的资产库，并通过 ID 引用。

例如：

```json
{
  "asset_id": "character_grandma_NN",
  "asset_type": "character",
  "age": 68,
  "identity_lock": true,
  "references": [
    "grandma_front.png",
    "grandma_side.png",
    "grandma_back.png"
  ],
  "appearance": {},
  "costume": {},
  "voice": {},
  "continuity_constraints": []
}
```

Cinema-9B 在生成每个镜头时自动引用这些信息，再由 Prompt Compiler 将必要的信息展开。

这能避免长剧中同一个人物被反复描述，导致服装、年龄、五官逐渐发生漂移。

# **四、十二项能力的详细设计**

## **C01 · 视觉提示词优化模型**

这是最容易开始训练、也最容易立即产生价值的能力。

### **输入**

- 用户简单自然语言。
- 图片、视频及音频参考的描述或已提取信息。
- 人物与场景资产信息。
- 目标生成模型。
- 已有镜头的上下文。
- 用户希望保留或者修改的内容。

例如用户只需要说：

> 在下雨的河边，奶奶推着小女孩准备离开，小男孩从远处跑过来，把半块金锁送给她。做成15秒写实短剧，人物和场景按照参考图。

模型需要自动完成场景分析、人物定义、动作拆解、摄影机设计、对白节奏、声音环境及保留约束。

### **输出**

以 H3 为例，将你提供的六段式提示词定义为一个专用输出协议。

```plaintext
H3PromptSchema
├── subject_definitions
├── summary
├── retention_analysis
├── detailed_description
├── overall_soundscape
└── non_diegetic_music
```

但内部仍采用结构化 JSON，最后由程序渲染成 H3 所需的文本。

```json
{
  "target_model": "minimax-h3-ref2va",
  "language": {
    "visual_description": "en",
    "dialogue": "zh-CN"
  },
  "subject_definitions": [
    {
      "subject_id": "S1",
      "asset_id": "location_riverbank",
      "reference_slot": "<Picture 1>",
      "role": "environment",
      "description": "Muddy riverbank under overcast rain...",
      "locks": [
        "boat on frame left",
        "shacks on frame right",
        "no visible text"
      ]
    }
  ],
  "summary": "...",
  "retention_analysis": [],
  "detailed_description": {
    "aspect_ratio": "9:16",
    "duration_sec": 15,
    "fps": 24,
    "shots": []
  },
  "overall_soundscape": [],
  "non_diegetic_music": {
    "enabled": false
  }
}
```

你的六段式模板非常适合作为 H3 的专业训练目标，但不应假定所有 H3 工作流都强制要求这个格式。当前导演台已经支持参考图片、视频、音频标签，以及公共提示词和逐段提示词的拼接。

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



### **不同生成模型分别建立 Prompt Dialect**

| Prompt Compiler | 专项优化方向               |
| --------------- | -------------------- |
| H3 FL2VA        | 时间、动作、表演、首尾帧、音画关系    |
| H3 REF2VA       | 参考素材绑定、主体保留、角色及场景一致性 |
| FLUX            | 主体、构图、摄影语言、光影、材质     |
| MOSS-Image      | 人像、审美、视觉细节           |
| Qwen-Image      | 图像生成、文字、参考图编辑        |
| LTX             | 视频运动、摄影机、控制条件        |
| Krea            | 审美、编辑指令、视觉风格         |
| Audio           | 音乐结构、声音事件、对白及环境      |

模型还应该能够根据底模特点决定 Prompt 的详细程度，而不是永远输出几千字。

## **C02 · 剧本编排**

用户给出一个简单故事之后，模型将其拆解为：

Story · 完整故事

Scene 01

Scene 02

Scene 03

建立

冲突

反应

转折

每个场景进一步拆解为可独立拍摄的 Dramatic Beats

其中最重要的概念是 **Dramatic Beat（叙事节拍）**。

它不等于音乐节拍，也不等于镜头，而是一次具有叙事意义的变化。

比如你提供的短剧，可以分解为：

| Beat | 事件         | 观众获得的信息  | 情绪 |
| ---- | ---------- | -------- | -- |
| B01  | 奶奶说两家不是一路人 | 家庭与身份差异  | 压抑 |
| B02  | 男孩突然从雨中出现  | 男孩没有离开   | 意外 |
| B03  | 女孩认出男孩     | 两人关系亲密   | 惊喜 |
| B04  | 男孩送出半块金锁   | 金锁具有特殊意义 | 感动 |

每个 Beat 再生成相应的镜头覆盖计划。

这样一个简单事件可以被多个不同镜头表达，而不必锁死在最初生成的分镜中。

## **C03 · 分镜构建**

我建议分镜模块至少输出如下字段。

| 字段                | 含义        |
| ----------------- | --------- |
| shot_id           | 镜头编号      |
| beat_id           | 所属叙事事件    |
| narrative_purpose | 为什么需要这个镜头 |
| shot_size         | 景别        |
| camera_angle      | 拍摄角度      |
| camera_position   | 摄影机位置     |
| camera_motion     | 运镜方式      |
| subject_action    | 人物动作      |
| start_state       | 起始画面状态    |
| end_state         | 结束画面状态    |
| dialogue          | 人物对白      |
| duration          | 目标剪辑时长    |
| coverage          | 所需补充机位    |
| handles           | 剪辑预留素材    |
| continuity        | 与前后镜头的关系  |
| transition        | 建议剪辑方式    |

其中 **coverage** 与 **handles** 很重要。

例如最终只需要一个3秒镜头，但生成时可以拍摄6秒，多预留动作开始、结束和人物反应。这给后续剪辑保留足够的自由度。

## **C04 · 视觉编排**

不仅要输出画面好看，还要输出明确的构图与摄影设计。

### **Visual Composition IR**

示意：将自然语言转换为主体位置、视觉重点、背景布局、运动方向及构图约束。

输出还可以包含归一化的画面坐标、Bounding Box、主体遮挡关系、前景中景背景，以及焦点变化。

这使得后续工具能够自动生成：

- 故事板草图。
- Blender / Three.js 虚拟机位。
- Depth Map、Pose Map 等控制素材。
- 图像生成区域约束。
- 首尾关键帧。

## **C05 · 动线编排**

这是普通提示词优化模型很少专门处理的能力，但对影视生产非常重要。

需要同时建模四种运动：

| 动线             | 内容           |
| -------------- | ------------ |
| Actor Blocking | 人物如何移动、站立和交互 |
| Camera Path    | 摄影机如何移动      |
| Gaze Path      | 人物视线如何变化     |
| Attention Flow | 观众视觉注意力如何变化  |

### **Scene Blocking · 俯视图**

场景空间、人物行动路径、视线与多机位关系示意。

模型可以输出二维或三维关键点序列：

```json
{
  "actor": "character_SYC",
  "coordinate_system": "scene_normalized",
  "trajectory": [
    {"time": 0.0, "position": [0.82, 0.25]},
    {"time": 1.5, "position": [0.73, 0.42]},
    {"time": 2.7, "position": [0.60, 0.65]}
  ],
  "motion": "run_then_stop",
  "gaze_target": "character_AHC",
  "end_pose": "panting",
  "continuity_constraints": [
    "maintain screen direction",
    "do not cross grandma",
    "preserve costume"
  ]
}
```

第一阶段不需要让 Qwen 精确预测人体骨骼的每个关节。它只负责动作规划，具体动作轨迹由专用工具、控制模型或3D系统实现。

## **C06–C07 · 摄影与连贯性管理**

建议建立独立的 **Continuity State Tracker**。

对于每个镜头，Cinema-9B 不仅需要描述发生了什么，还要记录镜头结束之后，世界处于什么状态。

例如：

| 属性   | 镜头开始 | 镜头结束  |
| ---- | ---- | ----- |
| 男孩位置 | 棚屋后方 | 女孩右侧  |
| 男孩服装 | 湿透   | 湿透    |
| 金锁   | 男孩手中 | 女孩手中  |
| 奶奶   | 握住车把 | 转头看男孩 |
| 降雨   | 中雨   | 小雨    |
| 摄影轴线 | A侧   | A侧    |

这就是一个简化的场景状态机。

它可以帮助模型在生成后续镜头时，避免出现已经交出去的金锁又重新回到男孩手中的问题。

## **C08 · 剪辑建议**

剪辑模块应该支持两种模式。

**Pre-edit Planning：** 在生成之前就预测需要什么镜头、怎么拍摄、预期如何剪辑。

**Post-edit Planning：** 在视频生成之后，根据实际素材、音乐、对白、表演及画面变化，重新制定剪辑方案。

### **Editorial Plan**

按照你提供的15秒分镜生成的时间轴示意。对白轨的位置需实际生成后重新对齐。

最终输出类似：

```json
{
  "operation": "insert_reaction_shot",
  "position_sec": 7.7,
  "source": "take_AHC_closeup_003",
  "source_in": 1.25,
  "source_out": 3.50,
  "transition": "hard_cut",
  "audio_transition": "J_cut",
  "purpose": "emphasize_emotional_reaction",
  "alternatives": [
    "extend_previous_shot",
    "generate_new_reaction_shot"
  ]
}
```

所有剪辑建议都应该能够转换成实际操作，而不是仅仅给出“加强情绪表达”“增加电影感”这样的泛泛建议。

## **C09 · 音频编排**

延续之前的能量曲线设计，我建议将音乐控制与视频控制同时纳入 Cinema IR。

### **Audio-Visual Energy Planning**

叙事情绪音乐能量剪辑密度视觉运动

025507510005101520253035

概念示例：在25秒处情绪达到峰值，音乐和剪辑反而突然减弱，形成留白。

音频模块输出的不仅是音乐 Prompt，还包括：

- 音乐段落、节奏、高潮与留白。
- 对白占用的时间区间。
- 拟音及环境音事件。
- 剪辑点与音乐的关系。
- 画面动作与音乐重音的关系。
- J-cut、L-cut、声音桥及混音计划。

Qwen3.5-9B 本身不应被假定具有原生音频理解能力。音频波形、节拍、乐句及能量特征可以由专门的本地音频工具提取，转换成结构化 Music Map 后输入模型。

## **C10 · 导演评价**

这一模块先不做复杂 Reward Model，而是训练结构化的诊断与修改能力。

例如输入你给出的 H3 Prompt，Cinema-9B 应当检查以下问题：

| 评价维度           | 应检查的问题          |
| -------------- | --------------- |
| Narrative      | 观众能否理解发生了什么     |
| Pacing         | 是否在过短时间内安排了太多动作 |
| Dialogue       | 对白是否有足够时间完整说完   |
| Cinematography | 景别及机位切换是否合理     |
| Blocking       | 人物位置和视线是否冲突     |
| Continuity     | 人物、道具、服装是否一致    |
| Prompt Quality | 描述是否存在矛盾或无效指令   |
| Feasibility    | 选定底模能否实际完成      |
| Audio          | 声音、对白及画面是否协调    |

例如你给出的15秒 Prompt 就有几个值得系统自动检查的细节：最后一个镜头安排了整理湿头发、喘气微笑、递出包裹和两句对白，还要求保留最终画面。2.8秒的时间可能不够自然完成所有表演，需要根据实际语音时长验证。

另外，`8K hyper-realistic` 可以作为审美描述，但不能替代真实的分辨率配置。

模型应该提出具体修正，而不只是输出一个评分。

# **五、C11–C12：最核心的模型组合与制作编排**

这部分才是 Cinema-9B 区别于普通影视专项 LLM 的主要技术壁垒。

## **5.1 不只是选择模型，而是生成制作配方**

需要同时控制以下参数。

| 参数类别           | 具体参数                                    |
| -------------- | --------------------------------------- |
| Model          | 底模、Checkpoint、版本、精度                     |
| Task Mode      | T2I、I2I、T2V、I2V、FL2V、R2V、V2V            |
| Adapter        | LoRA、ControlNet、其他条件适配器                 |
| Adapter Weight | LoRA强度、作用模块、作用阶段                        |
| Reference      | 图片、视频、音频、首尾帧                            |
| Sampling       | Steps、CFG、Sampler、Scheduler、Sigma Shift |
| Canvas         | 分辨率、比例、帧率、时长                            |
| Refinement     | 二采、局部重绘、超分、去闪烁                          |
| Identity       | 人物身份保持、经授权的角色替换                         |
| Audio          | 原生音频、配音、音效、音乐                           |
| Workflow       | 执行节点、依赖关系、分支                            |
| Iteration      | 多候选、重拍、补拍及精修计划                          |

以刚才的短剧为例，一个完整的制作配方可能是：

**Stage 01 · Asset Generation**

FLUX / Qwen-Image · 人物三视图、场景、道具

**Stage 02 · Keyframe Generation**

确定各机位关键帧、人物站位和视觉风格

**主镜头**

H3 Ref2V

角色一致性、表演、对白

**运动镜头**

H3 FL2V / Ref2V

奔跑、停止、位置变化

**反应镜头**

H3 I2V / Ref2V

自然表情、微表情

**道具特写**

FLUX → H3 I2V

金锁细节及手部动作

**Stage 03 · Multi-take Generation**

不同 Seed、模型、LoRA、权重组合

**Stage 04 · Review & Reproduction**

外部 Director 审查、Cinema-9B 重新配置、局部补拍

**Stage 05 · Editing & Finishing**

剪辑、配乐、音效、调色、精修及导出

## **5.2 建立完整的模型与 LoRA 注册表**

不要让 Cinema-9B 凭记忆生成模型文件名。

每一个模型必须具有唯一 ID、版本、文件哈希及能力描述。

```json
{
  "id": "h3_realism_v3",
  "type": "lora",
  "base_family": "minimax-h3-ref2va",
  "capabilities": [
    "natural_skin",
    "photorealistic_people",
    "reduced_ai_appearance"
  ],
  "compatible_tasks": ["r2v", "rv2v"],
  "weight_range": {
    "min": 0.0,
    "max": 1.2,
    "recommended": 0.65
  },
  "trigger_words": [],
  "known_conflicts": [],
  "behavior_profile": {},
  "example_assets": [],
  "license": {},
  "version": "3.0"
}
```

以上是注册协议示例，不代表这个 LoRA 真实存在。

模型注册表可以自动从 Hugging Face、Civitai、LiblibAI 收集信息，再通过人工筛选及本地生成实验完善画像。

严格离线运行时，只加载已经同步到本地的模型和注册数据。

## **5.3 自定义 Production Heads**

现在可以进一步收敛专用 Head 的具体设计。

**Qwen3.5-9B Shared Hidden States**

**Task Query Tokens**

MODEL

TASK

LORA

WEIGHT

PARAM

WORKFLOW

**Candidate-aware Joint Prediction Network**

Cross-Attention + Set Transformer

**Model Head**

动态候选排序

**Task Head**

任务类型分类

**Adapter Head**

多 LoRA 检索

**Weight Head**

连续权重回归

**Composition Head**

组合效果及冲突

**Parameter Head**

采样、时长、分辨率

**Workflow Head**

工作流及工具排序

**Action Head**

下一步执行动作

这里不建议简单使用 Qwen 最后一个 Token 作为所有任务的共享表示。

可以为每个任务引入专用的 Query Token 或注意力池化模块，分别提取与模型选择、LoRA、参数预测、工作流有关的信息。

最终让各个 Head 之间进行信息交互。例如，选择了 Ref2V 之后，Weight Head 就只能对兼容 Ref2V 的 LoRA 输出有效配置。

### **数值型预测也不应该全部使用文本生成**

| 输出        | 推荐模型方法                    |
| --------- | ------------------------- |
| 模型选择      | Candidate Ranking         |
| LoRA 选择   | Multi-label Ranking       |
| LoRA 权重   | Bounded Regression        |
| 采样步数      | 离散分桶或整数预测                 |
| 时长        | 回归 + 合法帧数映射               |
| 分辨率       | 合法候选选择                    |
| 多 LoRA 冲突 | Pairwise / Set Prediction |
| 工作流       | 模板选择 + 生成式参数补全            |
| 执行顺序      | 生成式规划 + DAG 校验            |

这是 Jev 思想与生成式控制模型的有机结合。

# **六、所有输出都需要程序级校验**

这一层非常重要。即使模型训练得很好，也不能让它直接决定任意工作流是否可以执行。

例如 H3 Director 当前区分 `fl2va` 和 `ref2va`，不同模式对应不同的模型及参考条件；外部素材组具有明确的参考图片、视频和音频数量限制。

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



Cinema Validator 应该负责以下确定性检查：

| 校验模块                | 检查内容                       |
| ------------------- | -------------------------- |
| Schema Validator    | JSON字段、类型、必填项              |
| Asset Validator     | 引用的图片、视频是否真实存在             |
| Reference Validator | Picture、Audio、Video 槽位是否正确 |
| Model Validator     | Checkpoint 与任务模式是否兼容       |
| Adapter Validator   | LoRA 是否匹配底模及版本             |
| Parameter Validator | 采样步数、权重及分辨率是否有效            |
| Timeline Validator  | 镜头是否重叠、缺失、超出时长             |
| Dialogue Validator  | 对白时长是否合理                   |
| DAG Validator       | 依赖关系是否完整、是否存在循环            |
| Runtime Validator   | 显存、模型文件及执行环境是否满足           |

这些约束不需要训练进模型才能实现。

**可确定的规则交给程序，不确定的创作与技术决策交给模型。**

# **七、Cinema-9B 的训练数据体系**

我们现在需要的不是一个通用影视问答数据集，而是十二种不同的专项任务数据集。

## **7.1 第一批数据规模**

### **建议初始训练集**

样本规模属于研发建议，并非现有数据量。

视觉 Prompt 优化

20,000

剧本编排

5,000

分镜构建

15,000

视觉编排

10,000

动线编排

8,000

摄影设计

8,000

连贯性管理

6,000

剪辑建议

10,000

音频编排

5,000

导演评价

10,000

模型及 LoRA 组合

20,000

制作工作流编排

15,000

规划总样本数

# **132,000**

这13万条是完整能力体系的目标规模，不建议第一天就全部构造。可以先完成1万～2万条高质量的核心数据启动训练。

## **7.2 数据来源**

| 数据来源                | 用途            |
| ------------------- | ------------- |
| Higgsfield 大师课及影视教程 | 提取专业制作方法      |
| 合法授权的电影、短片          | 学习镜头、构图、动线、剪辑 |
| H3 官方及社区优秀 Prompt   | 学习专业提示词       |
| ComfyUI 优质工作流       | 学习技术执行方法      |
| 模型及 LoRA 公开资料       | 构建能力画像        |
| 外部 Teacher LLM      | 构造剧本、分镜、优化示范  |
| 本地实际生成实验            | 学习真实模型组合及权重   |
| 导演台生产记录             | 持续增量学习        |

尤其推荐建立 **Prompt Reverse Engineering** 数据工厂。

把一条非常优秀的 H3 Prompt，自动还原成不同详细程度的用户输入。

例如同一份完整 Prompt 可以对应：

| 用户熟练程度 | 输入                    |
| ------ | --------------------- |
| 普通用户   | 小男孩冒雨跑来送女孩礼物          |
| 短剧创作者  | 河边雨中重逢，15秒，竖屏短剧       |
| 专业导演   | 四镜头正反打，先全景后特写，锁定人物身份  |
| 技术创作者  | H3 Ref2V，六张参考图、三条声音参考 |

这样模型就可以学习从不同程度的用户表达，补充出完整的专业制作指令。

不过，反向构造的简短 Prompt 与完整 Prompt 必须保持语义一致，不能把仅存在于训练答案中的关键剧情凭空当作用户要求。

## **7.3 训练数据分成三类**

| 类型                 | 数据结构              | 训练对象             |
| ------------------ | ----------------- | ---------------- |
| Generative Dataset | 输入 → 专业结构化输出      | Qwen LM Head     |
| Decision Dataset   | 上下文 + 候选项 → 选择及参数 | Production Heads |
| Trajectory Dataset | 状态 → 动作 → 结果 → 修正 | 多任务联合训练          |

这三种数据一定要分别维护。

尤其是 LoRA 权重，不能大量使用高级 LLM 猜测出来的数值作为真实标签。必须通过实际生成和导演最终选择逐渐积累。

# **八、增量训练路线正式确定**

我建议采用五个阶段。

V0.1

**Cinematic SFT**

冻结视觉编码器，LoRA 微调语言主干。学习 Prompt、剧本、分镜、构图、剪辑等专业输出。

V0.2

**Production Heads**

增加模型选择、LoRA检索、参数回归等专项 Head，优先冻结主干训练。

V0.3

**Composition Learning**

训练候选感知网络，学习多 LoRA 组合、权重响应及不同工作流的适用性。

V0.4

**Joint Policy Training**

联合训练语言生成与专项 Head，吸收真实导演台生产轨迹。

V1.0+

**Continual Learning**

持续接入新底模、新 LoRA、新工具及真实制作经验，周期性训练并验证。

训练策略可以采用：

| 模块                  | 第一阶段     | 后续阶段       |
| ------------------- | -------- | ---------- |
| Vision Encoder      | 冻结       | 必要时部分解冻    |
| Qwen Backbone       | LoRA SFT | LoRA或全参数微调 |
| LM Head             | 保留       | 持续专项生成训练   |
| Production Heads    | 随机初始化    | 持续训练       |
| Candidate Encoder   | 预训练表示    | 专项能力表示训练   |
| Composition Network | 暂不启用或简化  | 联合组合优化     |
| Replay Buffer       | 建立       | 持续历史样本回放   |

后期可以蒸馏至2B～4B模型，但第一代9B应该尽量充分学习完整能力，不必急于压缩。

# **九、Cinema-9B 的 API 设计**

建议所有能力都能独立调用，也支持统一入口。

```plaintext
POST /v1/prompt/enhance
POST /v1/script/compose
POST /v1/storyboard/plan
POST /v1/visual/compose
POST /v1/blocking/plan
POST /v1/camera/plan
POST /v1/continuity/check
POST /v1/editing/plan
POST /v1/audio/plan
POST /v1/director/review
POST /v1/models/compose
POST /v1/production/compile

POST /v1/production/plan
POST /v1/production/replan
```

External Director 可以直接调用这些接口。

例如：

```json
{
  "task": "production.plan",
  "intent": "制作90秒电影级产品发布视频",
  "assets": [
    "product_front.png",
    "product_back.png",
    "product_structure.step"
  ],
  "preferences": {
    "style": "premium industrial design",
    "aspect_ratio": "16:9",
    "quality_priority": "maximum",
    "execution": "offline"
  },
  "registry": "local-production-registry"
}
```

Cinema-9B 返回整个项目的 Cinema IR，Runtime 再逐个拆分为实际生成任务。

这样也允许外部 Director 单独要求重新编写某个镜头、增加一段音乐、调整某个 LoRA 或补拍一个反应镜头。

# **十、建议研发目录**

```plaintext
CinemaOS/
├── cinema-model/
│   ├── backbone/
│   ├── generative/
│   ├── production_heads/
│   ├── candidate_encoder/
│   ├── composition_network/
│   ├── training/
│   └── continual_learning/
│
├── cinema-ir/
│   ├── schemas/
│   ├── validators/
│   └── serialization/
│
├── cinema-compiler/
│   ├── minimax_h3/
│   ├── flux/
│   ├── qwen_image/
│   ├── moss/
│   ├── ltx/
│   └── audio/
│
├── cinema-skills/
│   ├── prompting/
│   ├── screenwriting/
│   ├── storyboard/
│   ├── cinematography/
│   ├── blocking/
│   ├── continuity/
│   ├── editing/
│   └── sound_design/
│
├── cinema-runtime/
│   ├── gpu_scheduler/
│   ├── model_manager/
│   ├── workflow_executor/
│   └── comfyui/
│
├── cinema-registry/
├── cinema-editor/
├── cinema-director/
├── cinema-experience/
└── cinema-datasets/
```

# **十一、最终研发优先级**

### **Cinema-9B R&D Roadmap**

0/14

P0 · 核心制作闭环

**Cinema IR**

统一结构化制作协议

**Prompt Engineering**

H3及多模型专用提示词

**Model Composition**

模型、LoRA及参数配置

**Production Planning**

完整工作流编排

**Dynamic Runtime**

8卡动态负载执行

P1 · 专业导演能力

**Storyboarding**

专业分镜构建

**Visual Composition**

视觉编排

**Blocking**

人物及摄影机动线

**Continuity**

主体及跨镜头一致性

**Editorial Planning**

自动剪辑与补拍

**Audio Direction**

音乐驱动的视频制作

**Director Review**

结构化导演评价

P2 · 专项模型进化

**Production Heads**

专项判别和回归模型

**Continual Learning**

持续增量训练及蒸馏

&#x20;复制研发任务清单

第一代不必等 Production Heads 全部训练完成才开始生产。可以先让 Qwen3.5-9B 通过 SFT 和结构化生成承担这些任务，同时记录所有实际执行结果，为专用 Head 提供真实训练数据。

目前仍需要通过实际实验确认新增 Head 的架构、LoRA组合泛化能力及训练数据规模。以上属于系统与模型设计，而不是已经验证过的训练结果。

# **十二、这个模型最终的定位**

我认为可以将 Cinema-9B 定义为：

**Cinema-9B — A Continually Learning Multimodal Model for Generative Media Production**

它的六项核心技术特征：

- **Model-aware Prompting**：理解不同生成模型的提示词语言。
- **Cinematic Intelligence**：理解剧本、分镜、摄影、动线与剪辑。
- **Generative Composition**：自主组合底模、LoRA、工具及参数。
- **Structured Production**：输出完整、可执行的影视制作计划。
- **Hybrid Prediction**：语言生成与专项判别、连续回归相结合。
- **Continual Learning**：从每一次实际制作中学习新的技术经验。

真正的目标不是让 Qwen3.5-9B 成为一个更会写 Prompt 的聊天机器人，而是让它成为一个**掌握大量生成模型能力、能够自主编排复杂制作流程、持续积累真实生产经验的多模态技术导演模型**。

外部 Director 可以不断更换，但 Cinema-9B 及其积累下来的制作能力、模型画像、工作流与训练数据，才是我们长期拥有的核心技术资产。
