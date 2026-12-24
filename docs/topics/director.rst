导演与决策循环
==============

导演台是 CinemaOS 的控制中枢。它读取制作状态，选择下一个制作动作，并为每个动作给出理由。决策由两层模型共同完成（见 :doc:`cinema-9b`）：

- **总导演**：外部大模型（GPT、DeepSeek、Claude 等），负责创意判断与总体决策；严格离线运行时由推理平台提供的本地大模型担任。
- **Cinema-9B**：专项导演团队，担任摄影指导、技术导演、分镜师、剪辑顾问与生成模型专家，以 C01–C12 的结构化协议回应总导演的调用，产出 Cinema IR（见 :doc:`cinema-ir`）。

两者都经推理接入层调用（见 :doc:`runtime`），CinemaOS 本身不运行模型。

角色
----

导演台由若干角色组成，共享同一份制作状态，各自负责一类动作。角色是提示、工具集与 Cinema-9B 能力的组合，而不是独立的服务。各角色对应的 Cinema-9B 能力：Creative Director 与 Story Designer 对应 C02；Music Director 对应 C09；Production Designer 对应 C04 与资产部分的 C11；Cinematographer 对应 C03、C05、C06、C07；Generation Supervisor 对应 C01、C11、C12；Editor 对应 C08；Producer 与审看对应 C10。

.. list-table::
   :header-rows: 1
   :widths: 22 48 30

   * - 角色
     - 职责
     - 主要动作
   * - Creative Director
     - 解析用户意图，形成创作简报：题材、受众、时长、风格、参考、禁区
     - ``PLAN_SCENE``
   * - Story Designer
     - 编写 Story Bible：人物、场景、事件、对白、情绪曲线与信息点
     - ``PLAN_SCENE``
   * - Music Director
     - 选择音乐模式，生成或修改音乐，维护 Music Map 与目标能量曲线
     - ``RECOMPOSE_MUSIC``、``RETIME``
   * - Production Designer
     - 生成角色、场景、道具资产，维护 Visual Bible 与一致性参考
     - ``CREATE_ASSET``
   * - Cinematographer
     - 搭建 Virtual Set，为每个事件设计机位与覆盖方案
     - ``CREATE_CAMERA``、``INSERT_SHOT``
   * - Generation Supervisor
     - 为每个 ShotSpec 选择底模、工作流、LoRA 组合与权重，决定 Take 数量
     - ``GENERATE_TAKE``、``COMPOSE_LORA``、``CHANGE_MODEL``、``CHANGE_WORKFLOW``、``REFINE_SHOT``、``EXTEND_SHOT``、``RESHOOT``
   * - Editor
     - 按电影语法与音乐结构剪辑，发现缺口并提出补拍
     - ``RECUT``、``LOCK_SEQUENCE``、补拍请求
   * - Producer
     - 管理预算、轮数与终止条件，决定进入下一阶段或交付
     - ``LOCK_SEQUENCE``、``FINALIZE``

决策提供者
----------

所有角色通过同一个接口获得决策：

.. code-block:: text

   decide(state_view, role, allowed_actions) -> Decision {
       action        # 符合动作空间 JSON Schema 的动作（见参考章节）
       rationale     # 决策理由：为什么做、希望观众感受到什么、提供什么新信息
       alternatives  # 考虑过但未采用的备选动作及其评估
       confidence    # 0–1
       provider      # chief-director / cinema-9b / hybrid / human
   }

- **ChiefDirector**：总导演模型结合检索得到的电影语法 Skills、Registry 摘要与状态摘要，以结构化输出给出创意与总体决策，并决定调用 Cinema-9B 的哪些能力。外部总导演可以更换，接口不变。
- **Cinema9B**：按能力协议给出专项结果。第一代以 SFT 与结构化生成承担全部能力；Production Heads 训练完成后，模型选型、LoRA 组合、权重与参数由专项头给出（见 :doc:`policy`）。
- **Hybrid**：默认模式。总导演定创意与总体方向，Cinema-9B 产出专业计划与制作配方；Cinema-9B 置信度低或属于未见过的情形时，交由总导演复核，复核意见作为纠正示范写入经验库。
- **Human**：可选的人工介入，与其他提供者使用同一格式，便于学习。

每个决策都经过 Cinema Validator 检查后才执行：Schema、资产、参考槽位、模型与适配器兼容、参数、时间线、对白、DAG 与运行时可用性（见 :doc:`cinema-ir`），以及预算是否允许。校验失败的决策连同失败原因返回给提供者重新规划，失败记录进入训练数据。

阶段循环
--------

.. code-block:: text

   for phase in [DEVELOP, PREVIS, SHOOT, DAILIES, EDIT, LOCK, FINISH, MASTER]:
       while not phase.done(state, budget):
           batch = plan(state, phase)          # 一批决策：例如一个场景的全部机位与 Take
           jobs  = compile(batch)              # Workflow Compiler：动作 → 任务
           submit(jobs); wait(jobs)            # 经 Inference Gateway 提交给 kLLM
           ingest(results)                     # 入库、质检、标注
           review(state, phase)                # 审看：缺口、问题、改进方向
           record(batch, results, review)      # 写入经验库
           if phase is EDIT and gaps: goto SHOOT or PREVIS (按缺口类型)

阶段之间的回退由剪辑阶段的缺口驱动，见 :doc:`editing-room`。

预算与终止
----------

设计原文强调不计推理成本，但仍需防止无限重生成。Producer 按以下配置控制：

.. list-table::
   :header-rows: 1
   :widths: 35 65

   * - 配置项
     - 含义
   * - ``max_rounds.<phase>``
     - 每个阶段的最大轮数
   * - ``max_takes_per_shot``
     - 单个 ShotSpec 的最大 Take 数（含补拍）
   * - ``max_reshoot_cycles``
     - 剪辑到补拍的最大往返次数
   * - ``gpu_hours``
     - 项目总 GPU 时长上限
   * - ``plateau_rounds``
     - 审看分数连续不提高的轮数达到该值即视为收敛
   * - ``lock_gap_priority``
     - 存在高于该优先级的缺口时不允许 Picture Lock

预算耗尽时，系统以当前最佳版本交付，并在交付包中列出未完成的缺口与原因。

审看
----

审看由 Cinema-9B 的导演评价能力（C10）完成：从叙事、节奏、对白、摄影、动线、连续性、提示词质量、可行性、声音九个维度检查剧本、分镜或成片，给出问题定位与可执行的修改指令，而不只是评分。总导演对关键节点（分镜确认、粗剪、锁定前）做总体审看。

在 External Review 模式下，可以另请外部高级模型审看成片或关键帧序列，输出与本地审看相同格式的审看记录。外部审看不直接修改工程，其意见由 Editor 与 Producer 决定是否采纳，采纳与否同样记入经验库。
