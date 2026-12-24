推理接入与调度
==============

设计原文第五章提出 Elastic Model Runtime：不把 GPU 永久分配给固定模型，而是按制作阶段动态加载、驻留与切换模型，以充分利用算力进行更多有效的创作。

在 CinemaOS 中，这项能力由 **kLLM 推理平台** 提供。kLLM 对外提供统一的推理与模型挂载接口，负责模型的加载、切换、驻留、GPU 分配与进程管理。CinemaOS 是这套接口的客户端：它决定“需要哪些推理、按什么顺序、以什么优先级”，并把结果纳入制作流程，但不加载任何模型权重，不启动推理服务，也不直接接触 GPU。

职责边界
--------

.. list-table::
   :header-rows: 1
   :widths: 28 36 36

   * - 事项
     - kLLM 推理平台
     - CinemaOS
   * - 模型加载、切换、驻留与卸载
     - 负责
     - 提供需求预告与驻留建议
   * - GPU 分配、显存管理、共享主机规则
     - 负责
     - 不涉及
   * - 推理进程的启动、健康检查与终止
     - 负责
     - 不涉及
   * - 模型与 LoRA 文件的存放
     - 负责
     - 只按标识引用
   * - 任务内容（模型、LoRA 组合与权重、工作流、输入、种子）
     - 执行
     - 决定
   * - 任务顺序、批次与优先级
     - 按自身策略排布
     - 提出
   * - 产物、元数据与决策记录
     - 返回
     - 入库（CAS、事件日志、经验库）

由此带来一条硬性约束：**CinemaOS 本身不运行任何神经网络。** 生成、理解、嵌入、评分、语音、音乐、音频分析中凡是需要模型的工作，都以任务形式提交给 kLLM。CinemaOS 本地只运行确定性的工具，例如 FFmpeg、OpenTimelineIO、响度计量与信号处理。

组件
----

.. list-table::
   :header-rows: 1
   :widths: 25 75

   * - 组件
     - 职责
   * - Inference Gateway
     - kLLM 接口的客户端封装：查询能力与模型目录、提交任务、查询状态、取回产物、取消本系统提交的任务。所有推理调用都经过它，便于统一记录与替换。
   * - Demand Planner
     - 根据任务队列与制作阶段生成需求预告，告诉 kLLM 接下来需要哪些模型、大致数量与先后顺序，使模型切换次数尽可能少。
   * - Job Scheduler
     - 从任务队列取任务，按模型与 LoRA 组合分组、按优先级排序后提交；控制并发；处理重试与超时。
   * - Workflow Compiler
     - 把 ShotSpec 与生成配置编译为 kLLM 可执行的任务描述：参数化任务，或与 ComfyUI 兼容的工作流图；按模板的 JSON Schema 校验。
   * - Local Tools
     - 本地确定性工具：FFmpeg（转码、拼接、调色、混音）、OpenTimelineIO、响度与同步检测。它们不占用 GPU。

接口约定
--------

kLLM 的具体接口由平台提供，CinemaOS 以抽象接口对接，接口到位后只需实现适配层。CinemaOS 对接口的需求如下：

.. code-block:: python

   class InferenceGateway(Protocol):
       def capabilities(self) -> list[Capability]: ...        # 能力清单，如 video.ref2va、vlm.chat
       def catalog(self) -> Catalog: ...                      # 模型、LoRA、工作流模板及其元数据
       def forecast(self, demand: DemandForecast) -> None: ...   # 需求预告与驻留建议，不要求立即执行
       def submit(self, job: JobSpec) -> JobId: ...
       def status(self, job_id: JobId) -> JobStatus: ...      # 排队、挂载中、运行中、完成、失败
       def result(self, job_id: JobId) -> JobResult: ...      # 产物与元数据
       def cancel(self, job_id: JobId) -> None: ...           # 只取消本系统提交的任务

任务描述 ``JobSpec`` 至少包含：

.. code-block:: yaml

   capability: video.ref2va
   model: minimax-h3-ref2va            # 平台目录中的模型标识
   loras:                              # 由 Cinema-9B 的制作配方决定，可为空
     - {id: lora-film-grain, weight: 0.6}
   workflow: {template: h3-ref2va-draft, params: {...}}   # 或 graph: 工作流图
   inputs: {refs: [cas:sha256:...], first_frame: cas:sha256:...}
   seed: 1874
   priority: production                # reshoot | production | exploration
   trace: {project: p01, shot_spec: S03-E02-C1, take: 4, decision: d-0192}

``JobResult`` 返回产物、实际使用的模型与 LoRA 版本、耗时、是否触发了模型切换以及切换耗时。CinemaOS 把这些值写入事件日志与 Registry，供调度与 Cinema-9B 学习使用（见 :doc:`registry`、:doc:`experience`）。

所需能力
--------

.. list-table::
   :header-rows: 1
   :widths: 25 45 30

   * - 能力
     - 用途
     - 典型模型
   * - ``llm.chat``
     - 总导演：创意判断与总体决策
     - 外部大模型（由平台路由），离线时为本地大模型
   * - ``cinema9b.*``
     - Cinema-9B 的 C01–C12 能力与统一入口（见 :doc:`cinema-9b`）
     - Cinema-9B（Qwen3.5-9B 主干 LoRA 与 Production Heads）
   * - ``vlm.chat``
     - 样片标注、审片、资产验收
     - 支持图像与视频输入的视觉语言模型
   * - ``embed.*``
     - 文本、图像、视频嵌入；能力画像与一致性检查
     - SigLIP 2、DINOv3、Qwen3-VL-Embedding、V-JEPA 2.1
   * - ``image.generate`` / ``image.edit``
     - 角色与场景资产、关键帧、故事板
     - FLUX.2、Qwen-Image、Z-Image、Krea 2、MOSS-Image、H3-Image 等（见 :doc:`ecosystem`）
   * - ``video.fl2va`` / ``video.ref2va``
     - 音视频联合生成的主力镜头
     - MiniMax H3
   * - ``video.generate``
     - 补充镜头与特殊镜头
     - Wan 2.2、LTX-2.3
   * - ``video.upscale``
     - 定稿超分
     - SeedVR2
   * - ``audio.tts``
     - 对白与旁白
     - IndexTTS-2、Qwen3-TTS、VoxCPM2、SoulX-Podcast
   * - ``audio.music``
     - 配乐与歌曲
     - ACE-Step 1.5、MiniMax Music3
   * - ``audio.foley``
     - 画面同步拟音
     - H3 音频重生成、HunyuanVideo-Foley
   * - ``audio.separate`` / ``audio.analyze``
     - 分轨；节拍、段落、和弦分析（Music Map）
     - Demucs、Beat This!、All-In-One、BTC
   * - ``score.*``
     - 自动指标，用作廉价标签
     - HPSv3、VQAScore、VideoScore 等
   * - ``train.*``
     - Cinema-9B 的训练与持续训练；资产 LoRA 训练
     - 平台的训练服务（接口待定）

平台暂未提供的能力，CinemaOS 以降级方式运行：例如音乐分析退回到纯信号处理，自动指标缺失时只用 VLM 评审。降级情况记入事件日志。

调度策略
--------

模型切换的时间由 kLLM 决定，但 CinemaOS 掌握接下来要做什么，因此负责让工作的排布对切换友好：

- **按模型分组**：同一模型、同一 LoRA 组合的任务尽量连续提交。拍摄阶段一次提交一个场景的全部机位与 Take。
- **阶段化需求预告**：每个制作阶段开始前提交需求预告，例如开发阶段以总导演与 Cinema-9B 为主，拍摄阶段以视频模型为主，样片阶段以 VLM 与嵌入模型为主。kLLM 据此整体换装，而不是逐任务切换。
- **优先级**：剪辑阶段提出的补拍任务（``reshoot``）优先于常规拍摄（``production``）；为训练 Cinema-9B 而做的探索性生成（``exploration``，见 :doc:`policy`）只在平台空闲时执行，由 kLLM 判断何时空闲。
- **切换代价入账**：每次结果中的切换耗时写入 Registry，Demand Planner 据此估算不同排布的总耗时。
- **失败处理**：任务失败时按原因重试或换配置；同一任务连续失败达到上限后标记为失败，失败原因记入经验库。CinemaOS 不处理平台侧的进程故障。

所有任务结果统一处理：产物写入 CAS，元数据（耗时、切换、模型与 LoRA 版本、完整配置）写入事件日志。

Cinema-9B 的服务与训练
----------------------

Cinema-9B 与其他模型一样由 kLLM 挂载与提供推理，CinemaOS 负责模型定义、训练数据、训练流程、评测与接口协议（见 :doc:`cinema-9b`）。需要与平台确定的事项：

- **自定义头**：Production Heads 与候选感知网络运行在主干隐状态上，需要平台支持主干加自定义头的推理，或以“主干输出隐状态 + 独立头服务”的方式提供；
- **版本与影子**：同时挂载当前版本与候选版本，供影子模式比较（见 :doc:`policy`）；
- **训练任务**：Cinema-9B 的 SFT、专项头训练与持续训练，以及资产 LoRA 训练（见 :doc:`ecosystem`），以 ``train.*`` 任务提交，由平台分配资源；训练数据与产物在 CAS 中按版本存放。

与建议研发目录的对应
--------------------

设计原文的研发目录中有 ``cinema-runtime/{gpu_scheduler, model_manager, workflow_executor, comfyui}``。由于模型加载与 GPU 管理由 kLLM 负责，这些模块在 CinemaOS 中实现为平台接口的客户端，不直接控制 GPU：

.. list-table::
   :header-rows: 1
   :widths: 24 76

   * - 目录
     - CinemaOS 中的职责
   * - ``gpu_scheduler``
     - Demand Planner 与 Job Scheduler：需求预告、按模型分组、优先级与并发控制；GPU 的实际分配由平台完成
   * - ``model_manager``
     - 平台目录与 Registry 的同步、驻留建议；不加载权重
   * - ``workflow_executor``
     - 任务提交、状态跟踪、重试与超时、结果入库
   * - ``comfyui``
     - 生成平台可执行的 ComfyUI API 格式工作流图，并校验节点与参数；不在本地运行 ComfyUI

设计原文 P0 中的 Dynamic Runtime（多卡动态负载执行）因此由 kLLM 平台与上述客户端共同完成：平台负责动态挂载与负载，CinemaOS 负责让任务排布对切换友好。
