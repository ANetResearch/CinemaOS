调研摘要
========

本章汇总设计阶段的四项调研。Cinema-9B 的设计依据见 :doc:`/proposal/cinema-9b`，模型生态的快照见 :doc:`/topics/ecosystem`。正文各章引用其结论；此处给出每项调研的范围、主要结论与公开来源。凡标注为“提议”的内容是本项目的设计，凡给出数值的阈值与权重都是初值，须在实测与评测后替换。

.. contents:: 本章内容
   :local:
   :depth: 1

A. H3 导演台节点包与 Higgsfield 制作方法
----------------------------------------

**范围**：ComfyUI_MiniMaxH3_Director 节点包（Apache-2.0）的源码；Higgsfield AI Academy 的 17 门课程、179 个课时页、配套 PDF、三个官方 Skill、Soul Directory、Camera Controls 与 Soul ID 帮助页。只有一门课程有完整字幕，视频本身未观看。

**节点包**

- 它是手动分镜时间轴加多段执行引擎，底层调用 H3 的 I2V 与 R2V 节点。
- 代码中有提示词增强模块与模板，但没有接入路由、调用点与前端，即没有在用的 LLM。
- “智能分割”只是对源视频做场景检测，不会自动拆镜头；运镜与景别没有专门字段，只能写在提示词文本中。
- LoRA 手动选择，每段最多 8 个；全部分段共用一个种子，没有多 Take 机制。
- 拼接为硬拼：画面只修接缝亮度，音频首尾相接，没有交叉淡化与配乐。
- 可直接复用：分段数据结构与导出格式、17k+5 帧时长换算、参考槽位约定、H3 结构化提示格式、段间运动承接（22 帧上下文）、加速一采加 latent 放大二采的定稿流程。

**Higgsfield 方法**

- 流程：先访谈再写剧本；按时长倒推镜头数；先锁定资产；低清一批 4 条草稿，选中后出高清定稿。
- 审片：动作、连续性、运镜三问；失败分层，每次只改一层；“四条全错就改提示词”；从每条生成中截取可用片段；180° 轴线；以上一镜末帧做匹配剪辑；成片按身份、关键道具、空间、调度、故事五项分开审核。
- 镜头词表：9 级景别、5 类角度、运镜四槽语法（移动方式、速度、构图、终止构图）与视场九档。
- 两个官方 Skill 对速度的写法互相矛盾（写明数值与避免精确数值），哪种适合 H3 须做 A/B 测试。
- 不采纳：模板中在不告知用户的情况下替换内容的规则、硬编码的审美偏好、特定模型专用的风格前缀与专有预设名。
- 两边都没有音乐驱动剪辑的方案，须自建。

**对应章节**：:doc:`/topics/coverage`、:doc:`/topics/director`。

**公开来源**

- https://github.com/AIMixer/ComfyUI_MiniMaxH3_Director
- https://higgsfield.ai/zh/academy/courses
- https://soul-directory.higgsfield.app/
- https://higgsfield.ai/camera-controls

B. 剪辑技艺与可执行剪辑规范
---------------------------

**范围**：拍摄覆盖实践；Murch、Dmytryk、Eisenstein、Pearlman、Bordwell 与 Thompson、Smith 的剪辑理论；连续性系统；景别与情绪强度的实证研究；镜头长度统计；预告片与短片结构；声音剪辑；计算剪辑文献。

**主要结论**

1. Murch 的“六法则”（情感 51%、故事 23%、节奏 10%、视线轨迹 7%、二维平面 5%、三维空间 4%）可以直接作为剪点软分的先验权重；其中连续性只占 16%，情感与故事压倒连续性。
2. 剪点评分须分两层：先用硬门槛排除身份、缺陷、跳切、越轴、台词中断等错误，再在可行剪点上按加权软分排序；惯用法可显式豁免个别门槛（例如有意的跳切）。
3. 镜头描述语言（SDL）参照 Prose Storyboard Language 的词汇与语法：同一份描述在规划时是计划值，在样片标注后是测量值，两者之差驱动修剪与补拍。
4. 连续性系统可以写成确定性检查：180° 规则、30° 规则、视线匹配、方向匹配、动作匹配（剪点在动作进行中，动作相位误差保守取 ±6 帧；有实验报告 ±12 帧内单次观看无显著差异）。
5. 景别与情绪强度相关，镜头长度近似服从对数正态分布；提议的节奏模型以唤醒度、景别、信息密度与幕结构决定局部中位时长，风格预设覆盖叙事、快剪、预告片与音乐录像。
6. 计算剪辑方面，EditIQ 的能量最小化与 BEAT 的小节级束搜索可直接借鉴为序列求解；FilmGPT 的自回归切点模型可作为节奏与故事分的数据驱动补充；EditDuet 与 CutClaw 的 Editor–Critic 循环对应审片的局部修改轮次。
7. 剪辑检测研究显示，专业影片场景内剪辑的漏检率约 25%、动作匹配约 32%；以此建立“剪辑不可见性”评测，目标为场景内漏检率不低于 20%。
8. 提议：可执行的 30 条剪辑惯用法、补拍请求格式与补拍顺序、样片标注格式、60–90 秒结构模板。

**对应章节**：:doc:`/topics/cinematic-grammar`、:doc:`/topics/editing-room`、:doc:`/topics/coverage`。

**主要公开来源**

- Murch, *In the Blink of an Eye*\ （节选）：https://sciencepolicy.colorado.edu/students/fysm1000-01/murch_2001_pp5-26.pdf
- Smith 与 Henderson，Edit Blindness：https://bop.unibe.ch/JEMR/article/view/2264
- Calbi 等，库里肖夫效应：https://www.frontiersin.org/articles/10.3389/fpsyg.2017.01684/full
- Leake 等，Computational Video Editing for Dialogue-Driven Scenes：https://graphics.stanford.edu/papers/roughcut
- Galvane 等，Continuity Editing for 3D Animation：https://ojs.aaai.org/index.php/AAAI/article/view/9288
- Prose Storyboard Language：https://arxiv.org/abs/1508.07593
- EditIQ：https://arxiv.org/abs/2502.02172
- FilmGPT：https://arxiv.org/abs/2607.14645
- BEAT：https://arxiv.org/abs/2605.27067
- LAVE：https://arxiv.org/abs/2402.10294
- EditDuet：https://arxiv.org/abs/2509.10761
- MovieNet：https://arxiv.org/abs/2007.10937
- MovieShots：https://arxiv.org/abs/2008.03548
- CutClaw：https://arxiv.org/abs/2603.29664
- Cinemetrics（Bordwell、Salt）：https://cinemetrics.uchicago.edu/

C. 从提示到模型配置的组合学习
-----------------------------

**范围**：适配器检索与画像、多 LoRA 组合、工作流选择、模型路由、奖励模型、偏好学习、JEPA 与潜空间世界模型、模仿学习、contextual bandit 与离线评估、持续学习。共核对 84 篇文献，每条结论注明核实级别。

**主要结论**

1. 单镜头的配置选择是一步决策，不是长时序控制；行为克隆的误差累积只出现在多阶段管线与修改循环中。
2. 大模型不知道 LoRA 的实际质量（Stylus 记录了其 LLM 组合器的失败；ComfyGen 显示只学最优工作流明显更差），外部大模型与 SFT 阶段的 Cinema-9B 应作为候选来源与基线，技术决策的标签来自实际生成结果。
3. 能力画像是基础。CARLoS 与 LoRA Scope 证明探针差分可以刻画 LoRA；LoRA Scope 显示偏好指标增益与人工判断的相关性很弱（ρ=0.30），因此画像需要多维度。现有文献没有系统测量权重维度。
4. “类似 JEPA”的合理落点是在冻结编码器空间中预测配置的结果，再用 CEM 在潜空间中规划，与 V-JEPA 2-AC 的结构一致；目标编码器冻结，不需要防坍缩机制。
5. 构建顺序：检索加结果预测式重排器（从第一天起就实现为世界模型）、潜空间规划、蒸馏为直接策略。
6. 算力不受限时应优化 N 选最优的效用：偏好种子离散度高的配置，同时惩罚模型不确定性。
7. 判定实验：Production Heads 在 300 条留出镜头上对基线的成对胜率须不低于 60%；随后检验嵌入预测头是否带来增益。
8. 许可风险：FLUX [dev] 许可把非商用限制延伸到衍生物，很可能覆盖基于它训练的 LoRA，商业用途须经法务确认。

**对应章节**：:doc:`/topics/registry`、:doc:`/topics/policy`、:doc:`/topics/experience`。2026-12-24 起，这些结论作为 Cinema-9B 的 Production Heads 与组合网络的设计依据（见 :doc:`/topics/cinema-9b`）。

**主要公开来源**

- Stylus：https://arxiv.org/abs/2404.18928
- CARLoS：https://arxiv.org/abs/2512.08826
- LoRA Scope：https://arxiv.org/abs/2612.14821
- Multi-LoRA Composition：https://arxiv.org/abs/2402.16843
- ComfyGen：https://arxiv.org/abs/2410.01731
- ComfyUI-R1：https://arxiv.org/abs/2506.09790
- RouteLLM：https://arxiv.org/abs/2406.18665
- I-JEPA：https://arxiv.org/abs/2301.08243
- V-JEPA：https://arxiv.org/abs/2404.08471
- V-JEPA 2 与 V-JEPA 2-AC：https://arxiv.org/abs/2506.09985
- HIJP：https://arxiv.org/abs/2610.23615
- Conservative Objective Models：https://arxiv.org/abs/2107.06882

D. 离线音频与 Music Map
-----------------------

**范围**：Seed Audio 1.5 的可用性；工作站已有的音乐、拟音与语音模型及其许可；音乐理解工具；音乐与视频对齐的研究；自动声音设计、混音与响度标准；离线音频流水线。

**主要结论**

1. Seed Audio 1.5 只提供在线 API，官方组织中没有权重，只能作为默认关闭的外部选项。
2. 工作站上的 MiniMax Music3 文件只是开放权重 MiniMax-Music3 的一个部件，完整推理还需要文本编码与解码器文件；许可允许商用，但有署名显示与营收门槛。
3. ACE-Step 1.5（MIT）是配乐主力：10–600 秒，可控速度、调与拍号，支持局部改写（Repaint）与风格迁移（Cover）。
4. MMAudio、YuE2、ThinkSound、SheetSage2 为非商用许可，不进入交付链路；可商用的拟音来源是 H3 自身的音频重生成与 HunyuanVideo-Foley（有地域限制）。
5. H3 的 fl2va 与 ref2va 输出 32 kHz 立体声；非剧中音乐字段可设为 ``N/A``，配乐可以与画面解耦；可以先合成对白再按对白生成口型。
6. BEAT（arXiv 2605.27067）已核实，其“小节”来自变点检测，不是乐理小节。
7. 提议：Music Map 数据格式、0–1 音乐能量公式、E²-DP 剪点算法、故事优先模式的速度拟合，以及三种音乐模式的操作顺序。

**对应章节**：:doc:`/topics/musicmap`、:doc:`/topics/audio`。

**主要公开来源**

- Seed Audio 1.5：https://seed.bytedance.com/en/blog/introducing-seed-audio-1-5-audio-creation-for-professional-production
- MiniMax-Music3：https://huggingface.co/MiniMaxAI/MiniMax-Music3
- MiniMax-H3：https://huggingface.co/MiniMaxAI/MiniMax-H3
- ACE-Step 1.5：https://github.com/ace-step/ACE-Step-1.5
- Demucs：https://github.com/adefossez/demucs
- All-In-One：https://github.com/mir-aidj/all-in-one
- Beat This!：https://github.com/CPJKU/beat_this
- BTC：https://github.com/jayg996/BTC-ISMIR19
- BEAT：https://arxiv.org/abs/2605.27067
- Tonal Interval Space 张力模型：https://pmc.ncbi.nlm.nih.gov/articles/PMC7712964
- EBU R128：https://tech.ebu.ch/publications/r128
- OpenTimelineIO：https://github.com/AcademySoftwareFoundation/OpenTimelineIO
