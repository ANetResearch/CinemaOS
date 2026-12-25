Cinema IR
=========

Cinema Production IR（以下简称 Cinema IR）是 CinemaOS 中与具体生成模型无关的影视制作中间表示，地位类似编译器的中间表示：Cinema-9B 与总导演产出 Cinema IR，各模型的编译器再把它转换为具体的提示词、参考素材与工作流。整个系统能否真正支持自动化生产，取决于这一层的设计。

本章依据设计原文 :doc:`/proposal/cinema-9b` 第三、四、六节。

为什么需要中间表示
------------------

Cinema-9B 不直接输出某个 ComfyUI 工作流 JSON，也不以 H3 的提示词格式作为唯一输出。原因是 H3、FLUX、LTX、Qwen-Image 以及未来的视频模型各有不同的提示词格式、参考素材机制与生成参数。以中间表示为界：

- 同一份创作计划可以由不同的生成模型执行；
- 新增一个生成模型只需新增一个编译器，模型与训练数据不受影响；
- 所有输出都可以在执行前做程序级校验。

顶层结构
--------

.. code-block:: text

   CinemaIR
   ├── metadata              版本、项目、语言、画幅、时长、许可类别、Registry 版本
   ├── creative_intent       创作简报：题材、受众、风格、参考、禁区、质量取向
   ├── story                 故事、场景序列、叙事节拍、对白、情绪曲线
   ├── asset_bible           人物、道具、场景资产，以 ID 引用
   ├── visual_bible          视觉风格：色彩、光影、质感、镜头语言约定
   ├── scenes                场景空间：布局、光源、时段、天气
   ├── blocking              人物动线、摄影机路径、视线路径、注意力流
   ├── shot_plan             分镜与覆盖方案（ShotSpec 列表）
   ├── production_recipes    每个 ShotSpec 或资产的制作配方
   ├── editorial_timeline    剪辑时间线与剪辑操作
   ├── audio_timeline        音乐、对白、音效、环境声与混音计划
   └── execution_graph       可执行的任务 DAG

``story`` 对应 Story Timeline，``shot_plan`` 与 ``production_recipes`` 对应 Production Timeline，``editorial_timeline`` 与 ``audio_timeline`` 对应 Editorial Timeline（见 :doc:`timelines`）。Cinema IR 以 JSON 存储并由 JSON Schema 约束；每次修改作为事件写入项目存储，形成版本（见 :doc:`project-store`）。剪辑时间线可以导出为 OpenTimelineIO。

资产以 ID 引用
--------------

人物、道具、场景资产不在每个提示词中重新定义，而是在 ``asset_bible`` 中统一登记，镜头以 ID 引用，由编译器在需要时展开。这避免长片中同一人物被反复描述而导致服装、年龄、五官逐渐漂移。

.. code-block:: json

   {
     "asset_id": "character_grandma_NN",
     "asset_type": "character",
     "age": 68,
     "identity_lock": true,
     "references": ["grandma_front.png", "grandma_side.png", "grandma_back.png"],
     "appearance": {},
     "costume": {},
     "voice": {},
     "continuity_constraints": []
   }

主要模块
--------

story：叙事节拍
~~~~~~~~~~~~~~~

叙事节拍（Dramatic Beat）是一次具有叙事意义的变化，不等于音乐节拍，也不等于镜头。每个节拍记录事件、观众获得的信息与情绪，并生成镜头覆盖计划。例如：

.. list-table::
   :header-rows: 1
   :widths: 10 34 32 24

   * - 节拍
     - 事件
     - 观众获得的信息
     - 情绪
   * - B01
     - 奶奶说两家不是一路人
     - 家庭与身份差异
     - 压抑
   * - B02
     - 男孩突然从雨中出现
     - 男孩没有离开
     - 意外
   * - B03
     - 女孩认出男孩
     - 两人关系亲密
     - 惊喜
   * - B04
     - 男孩送出半块金锁
     - 金锁具有特殊意义
     - 感动

shot_plan：分镜
~~~~~~~~~~~~~~~

每个镜头（ShotSpec）至少包含：

.. list-table::
   :header-rows: 1
   :widths: 24 76

   * - 字段
     - 含义
   * - ``shot_id`` / ``beat_id``
     - 镜头编号；所属叙事节拍
   * - ``narrative_purpose``
     - 为什么需要这个镜头
   * - ``shot_size`` / ``camera_angle``
     - 景别；拍摄角度
   * - ``camera_position`` / ``camera_motion``
     - 摄影机位置；运镜方式
   * - ``subject_action``
     - 人物动作
   * - ``start_state`` / ``end_state``
     - 起始与结束画面状态
   * - ``dialogue``
     - 人物对白
   * - ``duration``
     - 目标剪辑时长
   * - ``coverage``
     - 所需补充机位
   * - ``handles``
     - 剪辑预留素材
   * - ``continuity``
     - 与前后镜头的关系
   * - ``transition``
     - 建议剪辑方式

镜头的摄影字段使用镜头描述语言（SDL）的枚举（见 :doc:`cinematic-grammar`），同一份 SDL 在样片标注后成为测量值，两者之差驱动修剪与补拍（见 :doc:`editing-room`）。覆盖方案的组织见 :doc:`coverage`。

visual_bible 与构图
~~~~~~~~~~~~~~~~~~~

视觉编排（C04）把自然语言转换为主体位置、视觉重点、背景布局、运动方向与构图约束，可包含归一化画面坐标、包围框、遮挡关系、前中后景与焦点变化。由此可以自动生成故事板草图、虚拟机位、深度与姿态控制素材、区域约束与首尾关键帧。

blocking：动线
~~~~~~~~~~~~~~

动线编排（C05）同时描述四种运动：人物动线（Actor Blocking）、摄影机路径（Camera Path）、视线路径（Gaze Path）与观众注意力流（Attention Flow）。

.. code-block:: json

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
     "continuity_constraints": ["maintain screen direction", "do not cross grandma", "preserve costume"]
   }

连续性状态
~~~~~~~~~~

连续性状态追踪器为每个镜头记录开始与结束时的世界状态，形成简化的场景状态机：

.. list-table::
   :header-rows: 1
   :widths: 30 35 35

   * - 属性
     - 镜头开始
     - 镜头结束
   * - 男孩位置
     - 棚屋后方
     - 女孩右侧
   * - 男孩服装
     - 湿透
     - 湿透
   * - 金锁
     - 男孩手中
     - 女孩手中
   * - 奶奶
     - 握住车把
     - 转头看男孩
   * - 降雨
     - 中雨
     - 小雨
   * - 摄影轴线
     - A 侧
     - A 侧

后续镜头的起始状态必须与前一镜头的结束状态一致，除非叙事明确改变了状态。这一检查在规划时由 Cinema-9B 完成，在样片阶段由标注的实测状态复核。

production_recipes 与 execution_graph
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

制作配方覆盖模型、任务模式、适配器与权重、参考、采样、画布、精修、身份、音频、工作流与迭代计划十二类参数（见 :doc:`cinema-9b`）。``execution_graph`` 把全部配方展开为任务 DAG：节点是一次资产生成、关键帧、视频生成、精修、分析或剪辑渲染。

自协议 ``cinema9b/v0.2`` 起，执行图不由模型书写，而由 cinema-ir 编译得到。模型只写配方的 ``inputs`` 与 ``outputs``，以及输入输出无法表达的同阶段先后关系 ``after``；编译器据此生成三类边：

.. list-table::
   :header-rows: 1
   :widths: 18 82

   * - 边
     - 来源
   * - data
     - 配方的输入引用了另一配方的产物（如 ``R06.out``）。``asset:``、``ref:``、``cas:`` 开头的输入以及镜头与计划字段（如 ``SH03.beat``）不产生边。
   * - after
     - 模型声明的先后关系，用于输入输出无法表达的顺序，例如同一场景的镜头按顺序拍摄以保持连贯。
   * - gate
     - 放行策略。默认 ``stage_barrier``：一个配方等待前一个已声明阶段的全部配方完成（例如全部关键帧审看通过后再生成视频）；``data_only`` 只保留数据依赖与 ``after``。

编译时检查产物重复、引用未知配方、数据从后一阶段流向前一阶段以及环；任一错误都使编译失败，校验器把它们报告为错误。执行图只决定 CinemaOS 内部的提交顺序，推理平台只接收单个节点的任务描述，因此执行图的推导方式不影响与推理平台的接口。V0.1 教师示范中，模型书写的依赖有 83.1% 是数据依赖、16.2% 是前一阶段依赖，仅 0.7% 需要以 ``after`` 表达。DAG 经校验后由推理接入层分组提交（见 :doc:`runtime`）。

editorial_timeline 与 audio_timeline
~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

剪辑时间线记录镜头顺序、出入点、转场与声音剪辑偏移，以及可执行的剪辑操作（见 :doc:`editing-room`）。声音时间线记录音乐段落与 Music Map 引用、对白区间、拟音与环境声事件、剪点与音乐的关系、混音计划，并把叙事情绪、音乐能量、剪辑密度、视觉运动等曲线与画面放在同一时间轴上（见 :doc:`musicmap`、:doc:`audio`）。

编译器
------

每种生成模型有自己的提示词方言（Prompt Dialect），由对应的编译器负责：

.. list-table::
   :header-rows: 1
   :widths: 22 78

   * - 编译器
     - 专项优化方向
   * - H3 FL2VA
     - 时间、动作、表演、首尾帧、音画关系
   * - H3 REF2VA
     - 参考素材绑定、主体保留、角色与场景一致性
   * - FLUX
     - 主体、构图、摄影语言、光影、材质
   * - MOSS-Image
     - 人像、审美、视觉细节
   * - Qwen-Image
     - 图像生成、文字、参考图编辑
   * - LTX
     - 视频运动、摄影机、控制条件
   * - Krea
     - 审美、编辑指令、视觉风格
   * - Audio
     - 音乐结构、声音事件、对白与环境

以 H3 为例，六段式提示词定义为专用输出协议 ``H3PromptSchema``：

.. code-block:: text

   H3PromptSchema
   ├── subject_definitions
   ├── summary
   ├── retention_analysis
   ├── detailed_description
   ├── overall_soundscape
   └── non_diegetic_music

模型内部仍输出结构化 JSON，最后由程序渲染为 H3 所需的文本：

.. code-block:: json

   {
     "target_model": "minimax-h3-ref2va",
     "language": {"visual_description": "en", "dialogue": "zh-CN"},
     "subject_definitions": [
       {
         "subject_id": "S1",
         "asset_id": "location_riverbank",
         "reference_slot": "<Picture 1>",
         "role": "environment",
         "description": "Muddy riverbank under overcast rain...",
         "locks": ["boat on frame left", "shacks on frame right", "no visible text"]
       }
     ],
     "summary": "...",
     "retention_analysis": [],
     "detailed_description": {"aspect_ratio": "9:16", "duration_sec": 15, "fps": 24, "shots": []},
     "overall_soundscape": [],
     "non_diegetic_music": {"enabled": false}
   }

六段式是 H3 的专业训练目标，但不假定所有 H3 工作流都强制要求这一格式：编译器同时支持参考图片、视频、音频标签，以及公共提示词与逐段提示词的拼接（与 H3 导演台节点包的约定一致）。编译器还负责参考用途声明的展开、时长到合法帧数的映射，以及配乐字段的默认关闭（见 :doc:`audio`）。

校验器
------

即使模型训练得很好，也不能让它直接决定任意工作流是否可以执行。Cinema Validator 负责确定性检查：

.. list-table::
   :header-rows: 1
   :widths: 26 74

   * - 校验模块
     - 检查内容
   * - Schema Validator
     - JSON 字段、类型、必填项
   * - Asset Validator
     - 引用的图片、视频是否真实存在
   * - Reference Validator
     - Picture、Audio、Video 槽位是否正确，数量是否在模型限制内
   * - Model Validator
     - 检查点与任务模式是否兼容（例如 fl2va 与 ref2va 对应不同模型与参考条件）
   * - Adapter Validator
     - LoRA 是否匹配底模及版本
   * - Parameter Validator
     - 采样步数、权重、分辨率是否有效
   * - Timeline Validator
     - 镜头是否重叠、缺失、超出时长
   * - Dialogue Validator
     - 对白时长是否合理
   * - DAG Validator
     - 依赖关系是否完整、是否存在循环
   * - Runtime Validator
     - 所需模型与 LoRA 是否在推理平台目录中可用，平台是否报告可以执行

原则：**可确定的规则交给程序，不确定的创作与技术决策交给模型。** 这些约束不需要训练进模型；校验失败的输出连同失败原因返回给 Cinema-9B 重新规划，失败记录同时进入训练数据。
