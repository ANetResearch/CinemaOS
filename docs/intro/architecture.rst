系统架构
========

CinemaOS 是一个有状态的自主制作系统（Stateful Autonomous Production System）。系统的核心不是一条固定的工作流，而是一个围绕“制作状态”运转的决策闭环：导演根据当前状态选择下一个制作动作，执行层把动作编译为具体的生成或剪辑任务，结果写回制作状态，并作为一条轨迹进入制作经验库。

分层结构
--------

下表与设计原文第四章的系统框图一一对应。

.. list-table::
   :header-rows: 1
   :widths: 22 38 40

   * - 层
     - 组成
     - 主要产出
   * - 开发（Development）
     - Creative Director、Story Designer、Music Director
     - 创作简报、Story Bible、Visual Bible、Music Map、目标能量曲线
   * - 预演（Previsualization）
     - 资产生成、虚拟场景、故事板、Animatic
     - 角色/场景/道具资产、Virtual Set、机位方案、动态故事板
   * - 决策（Production Policy）
     - 总导演（外部大模型，离线时为本地大模型）与 Cinema-9B（C01–C12）
     - Cinema IR 与标准化的制作动作（Production Action）
   * - 执行（Dynamic GPU Runtime）
     - 各模型家族的编译器、Cinema Validator、推理接入（kLLM 平台负责模型挂载与 GPU）
     - 生成任务的执行结果（不可变素材）
   * - 样片（Rushes & Dailies）
     - 素材入库、技术质检、VLM 时间轴标注、一致性检查
     - 带标注的 Take、可用区间、缺陷记录
   * - 剪辑（Autonomous Editing Room）
     - Assembly → Rough Cut → Fine Cut → Picture Lock，缺口检测
     - OTIO 时间轴版本、补拍请求
   * - 完成（Finishing Studio）
     - 配乐、拟音、对白、混音、调色、精修、超分、合成
     - 分轨音频、调色后画面、成片
   * - 交付（Final Master）
     - 成片打包、经验入库、训练样本导出
     - 成片 + 工程 + 生产轨迹 + 训练样本

横向组件贯穿各层：

- **Project Store**：事件溯源的项目状态与内容寻址的媒体存储，见 :doc:`/topics/project-store`。
- **Timelines**：Story、Production、Editorial 三条时间轴，见 :doc:`/topics/timelines`。
- **Cinematic Skills**：可执行的电影语法库，见 :doc:`/topics/cinematic-grammar`。
- **Cinema IR**：与模型无关的制作中间表示、编译器与校验器，见 :doc:`/topics/cinema-ir`。
- **Registry**：模型、LoRA、工作流及其能力画像，覆盖整个模型生态，见 :doc:`/topics/registry`、:doc:`/topics/ecosystem`。
- **Continuity**：空间、主体、道具状态的一致性约束，见 :doc:`/topics/coverage`。
- **Experience**：制作轨迹数据库，见 :doc:`/topics/experience`。

制作闭环
--------

.. code-block:: text

   意图 ──► 开发 ──► 预演 ──► 拍摄（多机位 × 多 Take）──► 样片标注
                       ▲                                     │
                       │                                     ▼
                       └── 重新分镜 / 补拍 ◄── 缺口检测 ◄── 剪辑（Assembly → Rough → Fine）
                                                             │
                                  重新作曲 / 重定时 ◄────────┤
                                                             ▼
                                                  Picture Lock ──► 完成 ──► 交付

每一次箭头的选择都是一个制作动作（见 :doc:`/reference/action-space`），由决策层给出，附带决策理由、备选方案与置信度，并进入制作经验库。

控制流的三个层次
----------------

1. **阶段状态机**：项目按 DEVELOP、PREVIS、SHOOT、DAILIES、EDIT、LOCK、FINISH、MASTER 推进，EDIT 与 SHOOT、PREVIS 之间允许回退（补拍、重新分镜），音乐在 PREVIS、EDIT、FINISH 三处迭代（Co-evolution 模式）。
2. **动作循环**：在每个阶段内，决策层反复选择动作，执行层批量派发任务。生成任务数量大、耗时长，因此决策以“规划一批 → 派发 → 等待 → 审看”的节奏进行，而不是逐条阻塞。
3. **预算与终止**：每个阶段有可配置的轮数上限、单镜头 Take 上限与 GPU 时长上限；剪辑阶段在没有高优先级缺口且审看分数连续若干轮不再提高时进入 Picture Lock。预算耗尽时以当前最佳版本交付，并记录未完成的缺口。

运行形态
--------

- 单台多 GPU 工作站，Headless Linux 运行，无需图形界面。
- 全部推理与模型挂载由 kLLM 推理平台提供：平台负责模型的加载、切换、驻留与 GPU 分配，CinemaOS 只通过平台接口提交任务、取回产物（见 :doc:`/topics/runtime`）。
- 项目工程位于工作站本地的高速存储上，所有素材不可变，所有时间轴有版本。

运行模式
--------

.. list-table::
   :header-rows: 1
   :widths: 25 75

   * - 模式
     - 配置
   * - Air-gapped（默认）
     - 全部模型、素材、生成、分析与剪辑均在本地完成，不访问任何外部服务。
   * - External Review（可选）
     - 本地制作完成后，可将成片或关键帧提交给外部高级模型审片；审片意见作为普通的审看记录进入剪辑循环与经验库，不参与生成。
