模型生态与调配
==============

Cinema-9B 的模型组合能力（C11）与制作规划能力（C12）面对的不是固定的几个模型，而是整个开放生成模型生态：数十个基础模型家族，每个家族下有大量社区 LoRA 与其他适配器，并且每隔几周就有新家族、新版本与新类型出现。Z-Image、FLUX、Krea 2、Qwen-Image、MiniMax H3 等家族各有不同的提示词语言、任务模式、参数域与 LoRA 类别，Cinema-9B 都必须能够正确调配。

本章说明这个生态的规模与结构，以及 CinemaOS 为覆盖它所做的设计：家族描述、LoRA 功能分类、跨家族调配规则与可执行产物。

生态规模
--------

以下为 2026 年 12 月的快照，只说明覆盖面需要多大；实际可用的模型以推理平台目录与 Registry 为准（见 :doc:`registry`）。

**社区模型站。** Civitai 公开接口当前列出 23 种资源类型与 132 个基础模型标签（其中 93 个为活跃标签）。基础模型标签覆盖：

.. list-table::
   :header-rows: 1
   :widths: 16 84

   * - 模态
     - 基础模型标签（节选）
   * - 图像
     - SD 1.x、SD 2.x、SD 3.x；SDXL 及其衍生谱系 Pony、Illustrious、NoobAI；SDXL 与 SD 1.5 的 Lightning、Hyper、LCM、Turbo 加速变体；Flux.1 S/D、Flux.1 Krea、Flux.1 Kontext；Flux.2 D、Flux.2 Klein 4B/9B（含 base）；Flux.3、Flux.3 Klein；Qwen、Qwen 2、Qwen 2.1（含 Turbo）、Qwen 3；ZImageTurbo、ZImageBase；Krea 2（含 Turbo）、Krea 3；MOSS Image；HiDream、HiDream-O1；Chroma、Lumina、AuraFlow、PixArt、Kolors、Hunyuan、Ernie、Boogu、MageFlow、Ming Image、Anima、Fibo 2.0、Ideogram、MiniMax H3 Image、Wan Image 2.7 等
   * - 视频
     - Wan Video 2.1（1.3B、14B，t2v 与 i2v）、Wan Video 2.2（TI2V-5B、I2V-A14B、T2V-A14B）、Wan Video 2.5、2.7、3.0；LTXV、LTXV2、LTXV 2.3、LTXV 2.5；MiniMax H3；Hunyuan Video；CogVideoX；Mochi；SVD；Flux 3 Video 等
   * - 音频
     - ACE Audio、MiniMax Music 3、YuE2、Sonilo、Seed Audio
   * - 三维
     - Hunyuan3D、Tripo、Trellis.2 等
   * - 闭源服务
     - Sora 2、Veo 3、Kling、Seedance、Vidu、Seedream、Imagen 4、Nano Banana 等（只作为参照，不进入本地动作空间）

资源类型包括：Checkpoint、LORA、LoCon、DoRA、TextualInversion、Hypernetwork、Controlnet、Upscaler、MotionModule、VAE、TextEncoder、UNet、CLIPVision、Poses、Wildcards、Workflows 与 ComfyWorkflows、Detection、VisionLanguage、LLM 等。

**开源训练工具。** ai-toolkit 当前支持的开放权重模型约有：图像生成 37 个、指令编辑 13 个、视频 12 个、音频 3 个、多模态语言 1 个；支持 LoRA 与 LoKr 等适配器格式、按层选择训练、编辑模型的控制图训练。社区 LoRA 主要由这类工具产出，它们支持的家族范围也就是社区 LoRA 大量出现的范围。

**其他来源。** Hugging Face 是开放权重与官方 LoRA 的主要发布处；LiblibAI 等国内模型站也聚集了大量社区模型与工作流。

LoRA 的功能分类
---------------

社区站点的标签（style、concept、character、tool、slider 等）很粗，且同一 LoRA 往往打多个标签。对调配而言，重要的是 LoRA **在制作中起什么作用、如何影响其他参数**。CinemaOS 按功能把 LoRA 分为以下类别，每个 LoRA 可以属于多个类别，类别由画像实测确认，不只依赖作者的标签。

.. list-table::
   :header-rows: 1
   :widths: 16 30 54

   * - 类别
     - 典型示例
     - 调配规则
   * - 加速与蒸馏
     - Turbo、Lightning、Hyper、LCM、加速器 LoRA
     - 改变步数与 CFG 的合法域（例如 4–8 步、CFG 1），与其他 LoRA 叠加时权重须按加速版重新画像；草稿阶段优先使用，成片阶段由实测决定
   * - 风格
     - 电影感、胶片颗粒、年代质感、动画、CGI 卡通
     - 绑定 Cinema IR 的 ``visual_bible``，全片或整场一致使用；同类风格 LoRA 通常互斥
   * - 真实感与细节
     - 皮肤质感、细节增强、解剖修复
     - 常作为辅助叠加，权重较低；注意与风格 LoRA 的冲突
   * - 滑杆
     - 年龄、细节、真实感、表情、运动速度、体型
     - 权重可正可负，是连续控制量；由 Weight Head 以有界回归输出，边界为画像中的单调区间
   * - 角色与身份
     - 角色 LoRA、身份编辑 LoRA
     - 绑定 ``asset_bible`` 中的资产 ID；只用于项目拥有或已获授权的角色，禁止用于未授权的真实人物
   * - 概念、动作与表情
     - 特定动作、舞蹈、姿态、情绪表情
     - 绑定 ShotSpec 的 ``subject_action`` 与表演意图；视频家族中常需 i2v 或 t2v 专用版本
   * - 运动与镜头
     - 摄影机控制、俯仰与弧形运镜、人体运动改善、运动连续性修复
     - 绑定 ShotSpec 的 ``camera_motion``；与原生运镜控制（提示词、轨迹条件）二选一或互补，由实测决定
   * - 编辑与工具
     - 一致性、扩图、修复、换装、身份编辑、IC-LoRA（上下文控制）、通用编辑
     - 改变任务模式与输入要求（控制图、参考视频、遮罩），常有固定的触发短语；Task Head 与编译器联合处理
   * - 精修与超分
     - 放大、修复、增强
     - 用于精修阶段（Refinement），不进入首轮生成
   * - 转场
     - 视频转场效果
     - 绑定剪辑时间线上的转场需求，由剪辑规划（C08）提出
   * - 资产辅助
     - 角色设定图、三视图、调色板
     - 用于资产生成阶段，为 ``asset_bible`` 产出参考图

此外须注意：

- **同名多版本**：同一作者常为多个家族发布同名 LoRA（例如同时有 SDXL、Flux.1、Z-Image、Krea 2 版本）。Registry 中每个家族版本是独立条目，另以 ``concept_group`` 关联，供跨家族替换时参考，但效果须分别画像。
- **谱系兼容**：Pony、Illustrious、NoobAI 属于 SDXL 谱系，Flux.1 Krea 与 Flux.1 Kontext 与 Flux.1 D 有共同来源，加速版与原版共享结构。LoRA 能否跨谱系使用以家族描述中的兼容声明与快筛实测为准，不按名称推断。
- **双专家与多阶段**：Wan 2.2 A14B 的高噪与低噪专家需要分别加载与设置权重；部分视频 LoRA 以成对文件发布。家族描述中声明这类结构，Weight Head 分别输出。
- **内容安全**：社区资源中有相当比例不适合制作用途。Registry 导入时按内容标记与许可过滤，不安全或许可不明的资源只登记、不进入动作空间。

家族描述
--------

每个模型家族在 Registry 中有一份 **家族描述**\ （Family Descriptor），编译器、校验器与 Cinema-9B 都从这里读取家族知识，而不是写死在代码或模型参数中：

.. code-block:: yaml

   family: qwen-image
   lineage: qwen-image                  # 谱系，用于 LoRA 兼容判断
   variants:
     - {id: qwen-image-2.1, modes: [t2i, edit], steps: {default: 30}, cfg: {default: 4.0}}
     - {id: qwen-image-2.1-turbo, modes: [t2i, edit], steps: {default: 8}, cfg: {default: 1.0}, distilled: true}
   modes:
     t2i:  {inputs: [prompt], canvas: {min_side: 512, max_side: 2048, multiple_of: 16}}
     edit: {inputs: [prompt, control_images], control_images: {max: 3}}
   prompt_dialect:
     style: natural_language            # natural_language | tags | structured_timecode
     negative_prompt: optional
     languages: [zh, en]
     text_rendering: strong
     max_tokens: 1024
   adapters:
     formats: [lora, lokr]
     key_namespace: diffusers
     compatible_lineages: [qwen-image]
     experts: none                      # Wan 2.2 A14B 为 [high_noise, low_noise]
   sampling: {scheduler: flowmatch, shift: {default: 3.0}}
   license: {class: commercial_ok, note: "..."}
   compiler: generic_diffusers          # 或专用编译器，如 minimax_h3

以上数值为格式示例，实际值以发布方说明与实测为准。视频家族另有帧率、合法帧数网格（如 H3 的 17k+5）、时长上限、是否联合生成音频、首尾帧与参考槽位约定；音频家族另有时长范围、速度与调的控制方式、可否局部改写。家族描述由人工维护，平台目录出现新模型时提示补全。

编译覆盖分级
------------

.. list-table::
   :header-rows: 1
   :widths: 14 30 56

   * - 级别
     - 内容
     - 适用
   * - A 级
     - 专用编译器、完整的提示词方言、实测的能力画像与配方
     - 主力家族：MiniMax H3（FL2V、Ref2V）、H3-Image、FLUX.2、Qwen-Image、Z-Image、Krea 2、LTX-2.3、Wan 2.2、ACE-Step、MiniMax Music 3 等
   * - B 级
     - 家族描述加通用编译器，快筛画像
     - 平台已提供、使用频率较低的家族
   * - C 级
     - 只登记目录信息与许可，不进入动作空间
     - 平台尚未提供、许可不允许或内容不适合的资源

级别随使用价值与实测结果调整：B 级家族在探索中表现突出时升为 A 级，补写专用编译器与配方。

跨家族调配
----------

一个项目通常同时使用多个家族，各家族之间以图像、视频、音频、首尾帧为接口，由 Cinema IR 统一描述（见 :doc:`cinema-ir`）。典型的分工：

.. list-table::
   :header-rows: 1
   :widths: 22 78

   * - 制作环节
     - 可选家族与 LoRA 类别
   * - 资产图
     - Qwen-Image、FLUX.2、Z-Image、Krea 2、MOSS-Image；资产辅助类 LoRA 出三视图与设定图，风格 LoRA 统一视觉
   * - 关键帧与编辑
     - Qwen-Image-Edit、FLUX Kontext、H3-Image、Krea 2 编辑；编辑与工具类 LoRA 处理换装、扩图、一致性
   * - 视频生成
     - MiniMax H3（对白、表演、参考一致性）、Wan 2.2、LTX-2.3 或 2.5；动作、运动与镜头类 LoRA；草稿阶段可用加速 LoRA
   * - 精修
     - 超分与修复模型、精修类 LoRA
   * - 声音
     - MiniMax Music 3、ACE-Step、TTS 与拟音模型（见 :doc:`audio`）

C11 在每个环节只在 Registry 中实际可用、许可允许、谱系兼容的候选上排序；候选通过能力画像编码，不凭记忆生成模型或文件名。C12 再把各环节串成完整配方与任务 DAG。

可执行产物
----------

对每个支持的家族与任务模式，Cinema-9B 经编译器产出可以直接执行的产物：

.. list-table::
   :header-rows: 1
   :widths: 24 76

   * - 产物
     - 内容
   * - 提示词
     - 按家族方言渲染的正向提示词，需要时含反向提示词；LoRA 触发词由编译器按 Registry 记录注入，不由模型自由生成
   * - 适配器栈
     - LoRA 列表、各自权重（双专家家族分别给出）、作用模块与阶段
   * - 参数集
     - 步数、CFG、采样器、调度器、Sigma Shift、分辨率、帧率、帧数、种子
   * - 输入清单
     - 参考图片、视频、音频、控制图、首尾帧、遮罩，各自的槽位与用途声明
   * - 执行描述
     - 推理平台的任务描述，或平台接受的工作流图（ComfyUI API 格式等）
   * - 校验报告
     - Cinema Validator 的检查结果（见 :doc:`cinema-ir`）
   * - 复现记录
     - 模型与 LoRA 的版本与哈希、全部参数、编译器版本，写入项目存储

资产 LoRA 训练
~~~~~~~~~~~~~~

长片中反复出现的角色、道具或场景，仅靠参考图可能不足以保持一致。此时 C12 可以在制作配方中加入一个 **资产 LoRA 训练** 阶段：

1. 从 ``asset_bible`` 的参考图出发，先生成并筛选一组多角度、多光照的训练图；
2. 自动生成训练标注，注入资产的触发词；
3. 按目标家族产出训练任务描述：数据集清单、适配器类型与秩、步数、学习率、分辨率分桶、采样提示；
4. 提交推理平台的训练服务执行（项目负责人当前使用 ai-toolkit 训练，它覆盖本章所列的大部分家族），产物登记为项目私有的 Registry 条目，完成画像后作为角色与身份类 LoRA 使用。

训练只用于项目拥有或已获授权的资产。训练任务的接口与资源申请方式待与平台确定（见 :doc:`runtime`）。

对 Cinema-9B 的要求
-------------------

- **方言条件化**：C01 以目标家族的家族描述与少量范例作为上下文生成提示词，而不是只记住几种固定格式。新家族加入后，先以“家族描述 + 范例”运行，再在持续训练中补充数据。
- **功能分类感知**：C11 的候选编码包含 LoRA 的功能类别、谱系与画像；加速、滑杆、编辑、双专家等类别对参数与任务模式的影响由各 Production Head 联合处理。
- **训练数据覆盖**：Decision Dataset 按家族与 LoRA 类别分层，主力家族占多数，其余家族保留少量探索样本；评测中单列留出 LoRA 与 **留出家族**\ （训练中从未出现，只有家族描述与范例），检验对新 LoRA 与新家族的泛化（见 :doc:`datasets`、:doc:`policy`）。

新家族的接入
------------

1. 平台目录出现新模型；Registry 导入并登记许可与谱系。
2. 维护者编写家族描述；与已有家族同构时直接复用通用编译器（B 级）。
3. 快筛画像：在探针集上生成，确认任务模式、参数域与方言（见 :doc:`registry`）。
4. 导入该家族的社区 LoRA，按功能分类并画像。
5. 以家族描述与范例运行 Cinema-9B；数据引擎在平台空闲时积累该家族的探索样本。
6. 样本充足且表现良好时升为 A 级，补写专用编译器，纳入下一轮持续训练。

来源
----

- Civitai 公开接口的资源类型与基础模型枚举，以及各主力家族下载量靠前的 LoRA 抽样（2026-12-24 查询）。
- ai-toolkit 的支持模型列表（https://github.com/ostris/ai-toolkit ，2026-12-23 版本）。

以上只作为生态规模与结构的参照；各模型与 LoRA 的能力、许可与可用性以发布方说明和本地实测为准。
