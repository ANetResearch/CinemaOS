Cinema-9B
=========

Cinema-9B 是 CinemaOS 持续训练的核心模型：一个面向生成式视觉媒体的 **多模态制作规划模型**\ （Multimodal Production Planner）。它不是单纯的 LoRA 路由器，也不是通用的导演大模型，而是一个掌握大量生成模型能力、能够自主编排复杂制作流程、持续积累真实生产经验的多模态技术导演模型。

目标：将用户不专业、不完整的自然语言创作需求，转换成专业、完整、结构化、可执行、可反复优化的影视制作工程。

本章是设计原文 :doc:`/proposal/cinema-9b` 的正式展开。原文中的设计决定在此照录；为落地而补充的细节注明依据。

定位与分工
----------

.. list-table::
   :header-rows: 1
   :widths: 24 76

   * - 角色
     - 承担者与职责
   * - 总导演
     - 外部大模型（GPT、DeepSeek、Claude 等），负责创意判断与总体决策。外部总导演可以更换；严格离线运行时由本地大模型担任（见 :doc:`director`）
   * - 专项导演团队
     - Cinema-9B，担任摄影指导、技术导演、分镜师、剪辑顾问与生成模型专家，以结构化协议回应总导演的每一次调用
   * - 执行层
     - CinemaOS 的编译器、校验器与推理接入层：把 Cinema-9B 的计划编译为具体任务，经 kLLM 推理平台执行（见 :doc:`runtime`）

外部总导演可以不断更换，但 Cinema-9B 及其积累下来的制作能力、模型画像、工作流与训练数据，是项目长期拥有的核心技术资产。

服务定位
--------

（2026-12-26 补充，依据项目负责人的说明。）Cinema-9B 在生产中的定位是 **制作优化服务**，不是独立的编剧。剧本与创意由用户、编剧或外部总导演提供；Cinema-9B 在此基础上把它们优化为可以执行的制作方案：

* **提示词优化**：把粗略的描述或草稿改写为目标模型专用的专业提示词（C01）；
* **分镜与运镜优化**：在既有剧本上安排镜头、景别、机位、运镜与时长（C03、C04、C05）；
* **生成模型的专用写法与参数**：按各图像与视频模型的特性选择写法、画质与镜头参数（焦段、景深、胶片质感等），以及模型与 LoRA 的组合（C01、C11、C12）。

C02 剧本写作保留为可选能力，主要用于补全或改写，而不是从零创作。一项优化是否成功，以三条为准：在同一模型、同一种子下，优化后的生成结果优于原始提示词；用户给出的人物、事件、台词与限制全部保留；参数选择的依据来自真实生成结果，而不是教师模型的先验。

基础模型
--------

基础模型确定为 **Qwen3.5-9B BF16**。保留其原生多模态输入（文本、图片、视频交错）与语言生成能力，在此基础上增加组合预测、连续参数预测与工具选择能力。Qwen3.5-9B 不被假定具有原生音频理解能力：音频的波形、节拍、乐句与能量由专门的分析工具提取为结构化的 Music Map 后输入模型（见 :doc:`musicmap`）。

第一代以 9B 规模充分学习完整能力，不急于压缩；后期可蒸馏为 2B–4B 模型。

能力体系
--------

十二项能力各有独立的输入输出协议，可以单独调用，也可以串联运行。C11 与 C12 是重点自研方向，其他能力为它们提供高质量的创作上下文。

.. list-table::
   :header-rows: 1
   :widths: 26 26 48

   * - 能力
     - 输入
     - 结构化输出
   * - C01 Prompt Engineering
     - 自然语言、参考素材
     - 不同底模专用的专业提示词
   * - C02 Screenwriting
     - 创意、故事梗概
     - 剧本、场景、人物、对白、叙事节拍
   * - C03 Storyboarding
     - 剧本、场景资产
     - 分镜脚本、景别、机位、时长
   * - C04 Visual Composition
     - 参考图片、视觉要求
     - 构图、光影、色彩、焦段、景深
   * - C05 Blocking
     - 场景、人物、动作
     - 人物站位、动线、视线与运动轨迹
   * - C06 Cinematography
     - 分镜、情绪、场景
     - 摄影机位置、运镜、镜头覆盖
   * - C07 Continuity
     - 多镜头、人物与道具
     - 连贯性约束、状态变化、资产锁定
   * - C08 Editorial Planning
     - 视频素材、剧本、音乐
     - 剪辑点、镜头顺序、转场与补拍建议
   * - C09 Audio Direction
     - 剧情、画面、音频分析
     - 情绪曲线、音乐结构、音效与对白计划
   * - C10 Director Review
     - 剧本、分镜或成片
     - 导演评价、问题定位、优化指令
   * - C11 Model Composition
     - 创作需求、模型池
     - 模型选型、LoRA 组合、连续权重
   * - C12 Production Planning
     - 以上全部信息
     - 完整的可执行制作工作流

各能力的要点：

- **C01**：输入为用户的简单描述、参考素材的描述或提取信息、人物与场景资产、目标生成模型、已有镜头上下文、需要保留或修改的内容；模型自动完成场景分析、人物定义、动作拆解、摄影机设计、对白节奏、声音环境与保留约束。输出是结构化的提示词对象，由程序渲染为目标模型的提示词方言（见 :doc:`cinema-ir`）。模型根据底模特点决定提示词的详细程度，不总是输出几千字。
- **C02**：把故事拆为场景，再把场景拆为可独立拍摄的 **叙事节拍**\ （Dramatic Beat）。叙事节拍是一次具有叙事意义的变化，不等于音乐节拍，也不等于镜头；每个节拍再生成镜头覆盖计划，使同一事件可以由多个不同镜头表达。
- **C03**：输出镜头编号、所属节拍、叙事目的、景别、角度、机位、运镜、人物动作、起止画面状态、对白、目标时长、所需补充机位（coverage）、剪辑预留素材（handles）、与前后镜头的关系、建议剪辑方式。coverage 与 handles 尤其重要：成片只需 3 秒的镜头，生成时可以拍 6 秒，预留动作的开始、结束与人物反应。
- **C04**：输出归一化画面坐标、包围框、遮挡关系、前中后景与焦点变化，供故事板草图、虚拟机位、深度与姿态控制素材、区域约束与首尾关键帧使用。
- **C05**：同时建模人物动线、摄影机路径、视线路径与观众注意力流，输出二维或三维关键点序列。第一阶段只做动作规划，不预测骨骼关节；具体轨迹由专用工具、控制模型或三维系统实现。
- **C06–C07**：连续性状态追踪器（Continuity State Tracker）为每个镜头记录镜头结束时世界的状态，形成简化的场景状态机。
- **C08**：支持剪前规划与剪后规划两种模式；所有建议都能转换为实际剪辑操作（见 :doc:`editing-room`）。
- **C09**：输出音乐段落、节奏、高潮与留白，对白占用区间，拟音与环境声事件，剪点与音乐的关系，动作与音乐重音的关系，J 剪辑、L 剪辑、声音桥与混音计划（见 :doc:`audio`）。
- **C10**：先不做复杂的奖励模型，而是训练结构化的诊断与修改能力，从叙事、节奏、对白、摄影、动线、连续性、提示词质量、可行性、声音九个维度检查，并给出具体修正而不只是评分。例如：一个 2.8 秒的镜头安排了多个动作与两句对白，须按实际语音时长验证是否来得及；“8K”一类审美描述不能替代真实的分辨率配置。
- **C11–C12**：见下文“制作配方”。

总体架构
--------

Cinema-9B 采用 **生成式与判别式并存的混合架构**\ （Generative + Discriminative Hybrid）：既不是在 Qwen 上简单加一个分类头，也不是让模型把所有参数都以 JSON 文本生成。

.. code-block:: text

   用户自然语言 ─┐
   参考图片与视频 ─┤
   制作上下文（剧本、分镜、历史素材）─┤──▶  Qwen3.5-9B 多模态共享主干
   能力注册表（模型、LoRA、工具画像）─┘        （视觉编码器 + 语言表示）
                                                 │
                         ┌───────────────────────┴───────────────────────┐
                         ▼                                               ▼
                 Generative Head                                  Production Heads
                 自回归语言生成：                                   非自回归专项预测：
                 专业提示词、剧本与分镜、                              模型选型、LoRA 检索与组合、
                 构图与动线描述、导演评价、                            连续权重、生成参数、
                 结构化工作流计划                                    工具与工作流排序
                         └───────────────────────┬───────────────────────┘
                                                 ▼
                                     Cinema Production IR
                                                 ▼
                                 Workflow Compiler & Validator
                                                 ▼
                          H3 · FLUX · LTX · ComfyUI 工作流 · 音频 · FFmpeg

两点好处：保留语言模型生成复杂专业描述的能力（例如 H3 的六段式提示词）；针对具体技术决策训练专门的头，不必每次生成大量 token 来决定 LoRA 权重、采样步数或底模。整个系统能否支持自动化生产，取决于中间的 Cinema IR（见 :doc:`cinema-ir`）。

Production Heads
----------------

.. code-block:: text

   Qwen3.5-9B 共享隐状态
        │
   任务查询 token：MODEL · TASK · LORA · WEIGHT · PARAM · WORKFLOW
        │
   候选感知联合预测网络（Cross-Attention + Set Transformer）
        │
   Model Head · Task Head · Adapter Head · Weight Head · Composition Head · Parameter Head · Workflow Head · Action Head

- 不用最后一个 token 作为所有任务的共享表示，而是为每个任务引入专用的查询 token 或注意力池化，分别提取与模型选择、LoRA、参数、工作流有关的信息。
- 各头之间相互约束：例如选定 Ref2V 之后，Weight Head 只对兼容 Ref2V 的 LoRA 输出有效配置。
- 候选（模型、LoRA、工作流、工具）通过 **候选编码器** 进入网络，其输入是注册库中的能力画像（见 :doc:`registry`）。新 LoRA 完成画像即可被打分，无需改动网络结构。

.. list-table::
   :header-rows: 1
   :widths: 24 30 46

   * - 输出
     - 方法
     - 说明
   * - 模型选择
     - 候选排序
     - 对注册库中的兼容候选打分
   * - LoRA 选择
     - 多标签排序
     - 集合内交互由 Set Transformer 建模
   * - LoRA 权重
     - 有界回归
     - 边界取自画像的起效权重与崩坏权重
   * - 采样步数
     - 离散分桶或整数预测
     - —
   * - 时长
     - 回归加合法帧数映射
     - 例如 H3 的 17k+5 帧网格
   * - 分辨率
     - 合法候选选择
     - 候选来自模型与工作流的约束
   * - 多 LoRA 冲突
     - 成对或集合预测
     - 由 Composition Head 承担
   * - 工作流
     - 模板选择加生成式参数补全
     - —
   * - 执行顺序
     - 生成式规划加 DAG 校验
     - 校验由 Cinema Validator 完成

Composition Head 预测组合的效果与冲突。它的训练目标来自真实生成的结果：自动指标、评审与剪辑采用，以及输出在冻结编码器空间中的嵌入。后者对应“预测结果的表征，而不是预测像素”的 JEPA 思路，详细设计见 :doc:`policy`。

制作配方
--------

C11 与 C12 不只是选择模型，而是生成完整的制作配方，同时控制以下参数：

.. list-table::
   :header-rows: 1
   :widths: 20 80

   * - 类别
     - 参数
   * - Model
     - 底模、检查点、版本、精度
   * - Task Mode
     - T2I、I2I、T2V、I2V、FL2V、R2V、V2V
   * - Adapter
     - LoRA、ControlNet 与其他条件适配器
   * - Adapter Weight
     - LoRA 强度、作用模块、作用阶段
   * - Reference
     - 图片、视频、音频、首尾帧
   * - Sampling
     - 步数、CFG、采样器、调度器、Sigma Shift
   * - Canvas
     - 分辨率、画幅、帧率、时长
   * - Refinement
     - 二次采样、局部重绘、超分、去闪烁
   * - Identity
     - 人物身份保持、经授权的角色替换
   * - Audio
     - 原生音频、配音、音效、音乐
   * - Workflow
     - 执行节点、依赖关系、分支
   * - Iteration
     - 多候选、重拍、补拍与精修计划

一个短剧场景的配方示例：

1. **资产生成**：FLUX 或 Qwen-Image 生成人物三视图、场景与道具。
2. **关键帧**：确定各机位的关键帧、人物站位与视觉风格。
3. **分镜头生成**：主镜头用 H3 Ref2V（角色一致性、表演、对白）；运动镜头用 H3 FL2V 或 Ref2V（奔跑、停止、位置变化）；反应镜头用 H3 I2V 或 Ref2V（自然表情与微表情）；道具特写由 FLUX 出图再以 H3 I2V 动画化。
4. **多 Take 生成**：不同种子、模型、LoRA 与权重组合。
5. **审查与重制**：外部总导演审查，Cinema-9B 重新配置，局部补拍。
6. **剪辑与完成**：剪辑、配乐、音效、调色、精修与导出。

训练路线
--------

.. list-table::
   :header-rows: 1
   :widths: 12 22 66

   * - 版本
     - 阶段
     - 内容
   * - V0.1
     - Cinematic SFT
     - 冻结视觉编码器，以 LoRA 微调语言主干，学习提示词、剧本、分镜、构图、剪辑等专业输出
   * - V0.2
     - Production Heads
     - 增加模型选择、LoRA 检索、参数回归等专项头，优先冻结主干训练
   * - V0.3
     - Composition Learning
     - 训练候选感知网络，学习多 LoRA 组合、权重响应与不同工作流的适用性
   * - V0.4
     - Joint Policy Training
     - 联合训练语言生成与专项头，吸收真实导演台生产轨迹
   * - V1.0+
     - Continual Learning
     - 持续接入新底模、新 LoRA、新工具与真实制作经验，周期性训练并验证

.. list-table::
   :header-rows: 1
   :widths: 26 32 42

   * - 模块
     - 第一阶段
     - 后续阶段
   * - Vision Encoder
     - 冻结
     - 必要时部分解冻
   * - Qwen 主干
     - LoRA SFT
     - LoRA 或全参数微调
   * - LM Head
     - 保留
     - 持续专项生成训练
   * - Production Heads
     - 随机初始化
     - 持续训练
   * - Candidate Encoder
     - 预训练表示
     - 专项能力表示训练
   * - Composition Network
     - 暂不启用或简化
     - 联合组合优化
   * - Replay Buffer
     - 建立
     - 持续历史样本回放

第一代不必等 Production Heads 训练完成才开始生产：先由 Qwen3.5-9B 通过 SFT 与结构化生成承担全部任务，同时记录所有实际执行结果，为专项头提供真实训练数据。新增头的架构、LoRA 组合的泛化能力与训练数据规模，都须通过实验确认；本章是系统与模型设计，不是已经验证的训练结果。训练数据见 :doc:`datasets`，组合学习与持续训练见 :doc:`policy`。

接口
----

全部能力可以独立调用，也有统一入口：

.. code-block:: text

   POST /v1/prompt/enhance          C01
   POST /v1/script/compose          C02
   POST /v1/storyboard/plan         C03
   POST /v1/visual/compose          C04
   POST /v1/blocking/plan           C05
   POST /v1/camera/plan             C06
   POST /v1/continuity/check        C07
   POST /v1/editing/plan            C08
   POST /v1/audio/plan              C09
   POST /v1/director/review         C10
   POST /v1/models/compose          C11
   POST /v1/production/compile      C12

   POST /v1/production/plan         统一入口：返回整个项目的 Cinema IR
   POST /v1/production/replan       在已有 Cinema IR 上局部重规划

外部总导演可以直接调用这些接口，例如：

.. code-block:: json

   {
     "task": "production.plan",
     "intent": "制作90秒电影级产品发布视频",
     "assets": ["product_front.png", "product_back.png", "product_structure.step"],
     "preferences": {
       "style": "premium industrial design",
       "aspect_ratio": "16:9",
       "quality_priority": "maximum",
       "execution": "offline"
     },
     "registry": "local-production-registry"
   }

Cinema-9B 返回整个项目的 Cinema IR，CinemaOS 再逐个拆分为实际生成任务。外部总导演也可以单独要求重写某个镜头、增加一段音乐、调整某个 LoRA 或补拍一个反应镜头，对应 ``/v1/production/replan``。

部署
----

Cinema-9B 的权重（主干 LoRA 与各专项头）由 CinemaOS 训练与发布，推理由 kLLM 推理平台挂载提供，与其他模型一样经平台接口调用（见 :doc:`runtime`）。CinemaOS 负责模型定义、训练流程、数据、评测与上述接口协议；平台负责加载与执行。专项头需要平台支持在主干隐状态上运行自定义头，该接口与训练任务的资源申请方式待与平台确定。

核心技术特征
------------

- **Model-aware Prompting**：理解不同生成模型的提示词语言。
- **Cinematic Intelligence**：理解剧本、分镜、摄影、动线与剪辑。
- **Generative Composition**：自主组合底模、LoRA、工具与参数。
- **Structured Production**：输出完整、可执行的制作计划。
- **Hybrid Prediction**：语言生成与专项判别、连续回归相结合。
- **Continual Learning**：从每一次实际制作中学习新的技术经验。
