代码结构
========

代码结构采用 Cinema-9B 设计原文第十节的建议研发目录（见 :doc:`/proposal/cinema-9b`）。目录名使用连字符。已实现的部分中，``cinema-ir`` 与 ``cinema-forge`` 是同一 Cargo 工作区中的 Rust 包；``cinema-model/training`` 中的训练与评测脚本以 Python 编写，由 ``cinema-forge`` 作为子进程启动（见 :doc:`/topics/forge`）。下表说明每个目录的职责；括号内为设计原文之外的细化。

.. code-block:: text

   CinemaOS/
   ├── cinema-model/            Cinema-9B 模型定义与训练（见 Cinema-9B 一章）
   │   ├── backbone/            Qwen3.5-9B 主干的封装与 LoRA 配置
   │   ├── generative/          语言生成头的任务格式与结构化解码约束
   │   ├── production_heads/    Model、Task、Adapter、Weight、Composition、Parameter、Workflow、Action 头
   │   ├── candidate_encoder/   候选编码器：读取 Registry 的能力画像、功能类别与谱系
   │   ├── composition_network/ 候选感知联合预测网络（Cross-Attention + Set Transformer）
   │   ├── training/            V0.1–V0.4 训练流程、评测与判定实验（冻结编码器特征离线缓存）
   │   └── continual_learning/  持续训练、回放缓冲、影子评估与晋升
   ├── cinema-ir/               （Rust）协议类型、家族描述、注册协议、H3 渲染、Cinema Validator、确定性解析
   │   ├── schemas/             Cinema IR 十二个顶层模块的 JSON Schema（含三条时间轴）
   │   ├── validators/          Cinema Validator 的十个校验模块
   │   └── serialization/       JSON 读写、事件化差分、OpenTimelineIO 导出
   ├── cinema-compiler/         各模型家族的编译器：Cinema IR → 提示词、参考清单、任务或工作流图
   │   ├── minimax_h3/          H3 FL2VA、REF2VA、H3-Image（H3PromptSchema）
   │   ├── flux/
   │   ├── qwen_image/
   │   ├── moss/
   │   ├── ltx/
   │   ├── audio/
   │   └── （generic/）         由家族描述驱动的通用编译器，覆盖 B 级家族（见模型生态一章）
   ├── cinema-skills/           电影语法与制作知识，供总导演与 Cinema-9B 检索
   │   ├── prompting/           各家族提示词方言要点与范例
   │   ├── screenwriting/       叙事结构、叙事节拍、信息控制
   │   ├── storyboard/          覆盖方案模板、镜头功能
   │   ├── cinematography/      景别、角度、运镜、镜头描述语言
   │   ├── blocking/            人物动线、摄影机路径、视线与注意力
   │   ├── continuity/          180° 规则、30° 规则、视线与方向匹配、状态连续
   │   ├── editing/             剪辑惯用法 I01–I30、剪点规则、节奏模型
   │   └── sound_design/        声音分层、J/L 剪辑、静默、音乐模式
   ├── cinema-runtime/          推理接入：kLLM 接口客户端（不直接控制 GPU，见推理接入一章）
   │   ├── gpu_scheduler/       需求预告、按模型分组、优先级与并发控制
   │   ├── model_manager/       平台目录与 Registry 的同步、驻留建议
   │   ├── workflow_executor/   任务提交、跟踪、重试、结果入库
   │   └── comfyui/             生成平台可执行的 ComfyUI API 格式工作流图
   ├── cinema-registry/         注册协议、家族描述、来源采集、能力画像、冲突对、许可
   ├── cinema-editor/           剪辑室：样片标注、剪点评分、节奏模型、序列求解、审片、补拍请求；（Music Map 与混音计划）
   ├── cinema-director/         导演台：角色、决策提供者、阶段循环、预算与终止；（预演：动态故事板、Virtual Set、Animatic）
   ├── cinema-experience/       制作轨迹记录、Trajectory 与 Decision 数据导出
   ├── cinema-datasets/         十二个专项数据集的构造、反向构造、过滤、版本冻结与留出集（tasks/ 教师模板，seeds.yaml 种子词表）
   ├── （cinema-forge/）        （Rust）训练控制台：网页界面与接口、数据集构建、训练与评测调度
   ├── （cinema-store/）        项目存储：事件日志、物化视图、CAS 与版本图（见项目存储一章）
   └── （cinema-cli/）          命令行与项目管理：cinema new、run、status、export，交付打包

（细化）站点配置（允许的 GPU、平台地址、预算默认值）放在部署目录，不进入代码仓库。

技术选择
--------

.. list-table::
   :header-rows: 1
   :widths: 25 75

   * - 方面
     - 选择
   * - 语言
     - Rust（协议、校验、编译与服务）；Python 3.11 及以上用于训练与评测脚本
   * - 存储
     - SQLite（WAL）起步，存储接口可切换至 PostgreSQL；媒体使用本地 CAS
   * - 时间轴
     - OpenTimelineIO
   * - 渲染与混音
     - FFmpeg；Virtual Set 使用 Headless Blender
   * - 推理
     - 全部经由 kLLM 推理平台的接口；CinemaOS 不加载模型、不管理 GPU
   * - Schema
     - JSON Schema（动作、工作流模板参数、标注格式）
   * - 训练
     - PyTorch、Transformers 与 PEFT；Cinema-9B 主干以 LoRA 微调，由 Cinema Forge 调度训练与评测子进程；冻结编码器的特征离线计算并缓存
