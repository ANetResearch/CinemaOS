制作动作空间
============

设计原文 6.2 节定义了标准化的 Production Action Space。本章给出每个动作的参数与执行语义。动作以 JSON 表示，并由 JSON Schema 校验；Schema 文件随代码发布于 ``cinema-ir/schemas/``。

通用字段
--------

.. code-block:: json

   {
     "action": "GENERATE_TAKE",
     "id": "act_...",
     "project": "proj_...",
     "scene": "scene_04",
     "event": "event_012",
     "purpose": "emotional_reaction",
     "rationale": "...",
     "budget": {"max_gpu_minutes": 120}
   }

``purpose`` 取值见 :doc:`/topics/cinematic-grammar` 中的镜头功能表；``rationale`` 必填，供经验库区分好的与坏的决策。

动作一览
--------

.. list-table::
   :header-rows: 1
   :widths: 20 30 50

   * - 动作
     - 具体行为
     - 主要参数
   * - ``PLAN_SCENE``
     - 重新规划场景及叙事
     - 场景 ID、事件列表（增删改）、情绪目标、信息点、与音乐段落的对应
   * - ``CREATE_ASSET``
     - 生成新的图片、人物、道具
     - 资产类型、描述、参考、模型与配置、候选数量
   * - ``CREATE_CAMERA``
     - 创建新的拍摄角度
     - Virtual Set 中的位置、朝向、焦距；景别、角度、运动方式
   * - ``GENERATE_TAKE``
     - 使用特定模型生成候选素材
     - ShotSpec ID、生成配置（见下）、候选数量、种子策略
   * - ``COMPOSE_LORA``
     - 选择多个 LoRA 及权重
     - LoRA 列表与权重、适用的 ShotSpec 或资产
   * - ``CHANGE_MODEL``
     - 更换基础生成模型
     - 目标模型、原因、适用范围
   * - ``CHANGE_WORKFLOW``
     - 更换生成流程
     - 目标工作流模板、参数覆盖
   * - ``EXTEND_SHOT``
     - 延长现有镜头
     - 源 Take 与区间、延长方向与时长、尾帧约束
   * - ``REFINE_SHOT``
     - 对已有镜头进行精修
     - 源 Take、精修类型（超分、修脸、重绘区域、去闪烁）
   * - ``RESHOOT``
     - 重新拍摄已有镜头
     - 源 ShotSpec、问题描述、配置变化
   * - ``INSERT_SHOT``
     - 添加新的叙事镜头
     - 事件、镜头功能、镜头描述、时长、参考、生成配置、候选数量
   * - ``RECUT``
     - 修改剪辑点与素材顺序
     - 父剪辑版本、编辑操作列表（插入、删除、替换、修剪、移动、J/L 错位）
   * - ``RECOMPOSE_MUSIC``
     - 重新生成或修改音乐
     - 音乐模式、目标能量曲线、时长、结构要求、参考段落
   * - ``RETIME``
     - 调整动作与音乐节奏
     - 剪辑版本、对齐目标（小节、乐句、重音）、允许的变速范围
   * - ``LOCK_SEQUENCE``
     - 锁定已完成的段落
     - 剪辑版本、锁定区间
   * - ``FINALIZE``
     - 完成最终制作
     - 锁定版本、交付规格（分辨率、帧率、响度目标）

生成配置
--------

``GENERATE_TAKE``、``INSERT_SHOT``、``RESHOOT`` 等动作携带统一的生成配置，这也是 Cinema-9B 的 Production Heads 需要预测的对象：

.. code-block:: json

   {
     "model": "h3-ref2va",
     "workflow": "h3.ref2va.default",
     "loras": [
       {"id": "human_realism", "weight": 0.65},
       {"id": "natural_expression", "weight": 0.8}
     ],
     "prompt": {"positive": "...", "negative": "..."},
     "sampler": {"steps": 8, "cfg": 1.0, "shift": 5.0},
     "resolution": [1280, 720],
     "duration_s": 2.8,
     "fps": 24,
     "references": ["character_a", "scene_04_master"],
     "first_frame": null,
     "last_frame": null,
     "seeds": [101, 202, 303, 404]
   }

上例中的 LoRA 与权重仅为格式示例，不是实测的最优值。

执行语义
--------

- 动作只追加新对象，不修改已有素材；``RESHOOT`` 产生新的 Take，旧 Take 仍可被剪辑使用。
- 动作可以批量提交；批内动作独立执行，失败不影响其他动作。
- 每个动作执行后产生一条结果记录，包括产物引用、耗时、失败原因与审看结果，作为经验库中的 Outcome。
