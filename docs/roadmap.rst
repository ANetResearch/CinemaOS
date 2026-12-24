路线图
======

第一代目标与设计原文第十一章一致：以 60～90 秒电影级短片为验收任务，把从意图到成片的全过程完全自动化，并保存全部制作轨迹，支持 Cinema-9B 的持续训练。暂不建设复杂的评价体系，不单独训练 JEPA 式世界模型（其思想体现在 Composition Head 的结果预测中，见 :doc:`topics/policy`），不开发大型前端。

研发分为两条并行的轨道：**制作系统**\ （里程碑 M0–M5）与 **Cinema-9B 模型**\ （版本 V0.1–V1.0+）。第一代 Cinema-9B 不必等 Production Heads 训练完成才开始生产：先以 SFT 与结构化生成承担全部能力，同时记录所有实际执行结果，为专项头提供真实训练数据。

里程碑
------

.. list-table::
   :header-rows: 1
   :widths: 10 25 40 25

   * - 编号
     - 名称
     - 内容
     - 验收
   * - M0
     - 基础设施
     - 项目存储（事件日志、CAS、版本图）；三条时间轴与 OTIO 读写；Registry 从推理平台目录导入；推理接入（Inference Gateway、需求预告、任务调度、工作流编译）；命令行入口
     - 经由 kLLM 接口完成图像、视频、LLM 三类任务，产物与元数据入库；Registry 列出平台提供的全部模型、LoRA 与工作流
   * - M1
     - 开发与预演
     - 创作简报、Story Bible、Visual Bible；角色与场景资产；Virtual Set 与机位；故事板；临时音乐与 Music Map；Animatic
     - 一个 Prompt 自动产出完整的开发文档、资产、带临时音乐的 Animatic
   * - M2
     - 拍摄与样片
     - 覆盖方案（每个事件多机位、多 Take）；动态选择模型、LoRA 与权重；批量生成；入库、技术质检、VLM 标注
     - 一个场景产出不少于 6 个机位 × 3 个 Take，全部带可用区间与剪辑点标注
   * - M3
     - 剪辑室
     - Assembly；按电影语法与音乐结构的 Rough Cut；Fine Cut（修剪、J/L-cut、停留）；缺口检测与补拍闭环；Picture Lock
     - 产出 60～90 秒的锁定版本，过程中至少完成一次“剪辑 → 补拍 → 重剪”往返
   * - M4
     - 完成
     - 按锁定版本重新作曲；拟音、对白、环境声；混音与响度；调色、精修、超分；合成与交付打包
     - 交付包包含成片、OTIO 工程、分轨音频、全部素材与配置清单
   * - M5
     - 经验与策略
     - 经验库回溯标签；LoRA 与模型能力画像；Production Heads 与组合网络；影子模式运行
     - Production Heads 在留出镜头上与 SFT 阶段的 Cinema-9B 及外部总导演进行成对比较，结果写入评估报告（判定实验 G4–G6，见 :doc:`topics/policy`）

研发优先级
----------

采用 Cinema-9B 设计原文第十一节的优先级（见 :doc:`proposal/cinema-9b`）：

.. list-table::
   :header-rows: 1
   :widths: 12 28 60

   * - 级别
     - 方向
     - 内容与对应章节
   * - P0
     - 核心制作闭环
     - Cinema IR（统一结构化制作协议，:doc:`topics/cinema-ir`）；Prompt Engineering（H3 及多模型专用提示词，:doc:`topics/ecosystem`）；Model Composition（模型、LoRA 及参数配置，:doc:`topics/registry`）；Production Planning（完整工作流编排，:doc:`topics/cinema-9b`）；Dynamic Runtime（多卡动态负载执行，由 kLLM 平台与推理接入层共同完成，:doc:`topics/runtime`）
   * - P1
     - 专业导演能力
     - Storyboarding、Visual Composition、Blocking、Continuity（:doc:`topics/coverage`、:doc:`topics/cinematic-grammar`）；Editorial Planning（自动剪辑与补拍，:doc:`topics/editing-room`）；Audio Direction（音乐驱动的视频制作，:doc:`topics/musicmap`、:doc:`topics/audio`）；Director Review（结构化导演评价，:doc:`topics/director`）
   * - P2
     - 专项模型进化
     - Production Heads（专项判别与回归模型）；Continual Learning（持续增量训练及蒸馏，:doc:`topics/policy`）

Cinema-9B 版本
--------------

.. list-table::
   :header-rows: 1
   :widths: 12 22 38 28

   * - 版本
     - 阶段
     - 内容
     - 验收
   * - V0.1
     - Cinematic SFT
     - 冻结视觉编码器，以 LoRA 微调主干；首批 1–2 万条高质量数据，重点覆盖 C01、C11、C12（:doc:`topics/datasets`）
     - 结构化输出通过 Cinema Validator 的比例；留出集上的专项评测；在 M1–M3 中实际承担全部能力
   * - V0.2
     - Production Heads
     - 模型选择、LoRA 检索、参数回归等专项头，冻结主干训练；数据来自数据引擎与经验库
     - 判定实验 G1–G3
   * - V0.3
     - Composition Learning
     - 候选感知网络：多 LoRA 组合、权重响应、工作流适用性；覆盖主力家族
     - 判定实验 G4–G6
   * - V0.4
     - Joint Policy Training
     - 语言生成与专项头联合训练，吸收生产轨迹；CEM 规划；影子模式
     - 判定实验 G7–G8；影子模式晋升条件
   * - V1.0+
     - Continual Learning
     - 持续接入新底模、新 LoRA、新工具与新家族；周期训练与验证；后期蒸馏为 2B–4B
     - 判定实验 G9；每个版本的晋升条件

第一代清单
----------

设计原文第十一章的 12 项研发清单与里程碑的对应：

.. list-table::
   :header-rows: 1
   :widths: 70 30

   * - 清单项
     - 里程碑
   * - 本地动态加载和卸载 LLM、VLM、H3、FLUX 等模型
     - M0（由 kLLM 平台提供，CinemaOS 负责需求预告与任务排布）
   * - 建立模型及 LoRA 注册库和工作流能力描述
     - M0（导入），M5（能力画像）
   * - 自动生成剧本、人物资产、场景及视觉风格指南
     - M1
   * - 生成音乐并提取节拍、段落及能量曲线
     - M1
   * - 建立动态故事板和虚拟多机位拍摄计划
     - M1
   * - 同一叙事事件自动生成多个机位、多条 Take
     - M2
   * - VLM 自动标注可用时间段、动作及异常
     - M2
   * - LLM 根据电影语法实施非线性剪辑
     - M3
   * - 根据音乐节奏重新调整剪辑点
     - M3
   * - 自动识别素材缺口、重新分镜及补拍
     - M3
   * - 自动完成调色、精修、音效和混音
     - M4
   * - 保存全部制作轨迹，支持 Cinema-9B 增量训练
     - M0 起贯穿，M5 训练

第一阶段的技术难点
------------------

设计原文指出三项最值得攻克的难点，分别对应以下工作：

- **跨模型画面一致性**：角色与场景以参考资产为中心，所有生成任务共享参考图与 Virtual Set 渲染；样片阶段以人脸与外观嵌入检查一致性，不达标的 Take 降权而不删除（见 :doc:`topics/coverage`）。
- **多机位表演对齐**：同一事件的各机位共享动作节拍表与时长约束，必要时以首尾帧约束对齐动作的起止（见 :doc:`topics/coverage`）。
- **动态 LoRA 兼容性**：LoRA 的能力画像记录与底模的兼容性、谱系、功能类别、权重响应曲线与冲突对，组合前先查画像（见 :doc:`topics/registry`、:doc:`topics/ecosystem`）。
