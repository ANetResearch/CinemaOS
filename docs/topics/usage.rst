使用 Cinema-9B
==============

本章说明如何调用 Cinema-9B：请求格式、十二项任务、输入与输出的处理、在 Cinema Forge 中试用，以及在推理平台上部署时需要满足的接口规格。任务协议的完整定义见 :doc:`cinema-9b`，校验与编译见 :doc:`cinema-ir`，训练控制台见 :doc:`forge`。

.. note::

   Cinema-9B 的权重、LoRA 适配器与检查点不开源，不随本仓库发布，也不适用仓库的开源许可证；使用、部署与分发须取得书面授权，联系 hi@anet0.com。仓库中的代码与文档以 ANet Open Source License 发布，见仓库根目录的 ``LICENSE``。

定位
----

Cinema-9B 是制作规划模型，不是对话模型。一次请求对应一项任务；模型只输出一个 JSON 对象。输出先经 Cinema Validator 做确定性校验，再由编译器转换为提示词、参数与执行图，最后交给生成模型执行。模型本身不加载生成模型、不调度计算卡，也不直接产出图像或视频。

.. list-table::
   :header-rows: 0
   :widths: 24 76

   * - 基座
     - Qwen3.5-9B（BF16）；训练只涉及语言部分，视觉编码器保持基座权重
   * - 适配方式
     - LoRA（秩 64，``lora_alpha`` 128），每个版本一份适配器
   * - 协议
     - ``cinema9b/v0.2``\ （见 ``cinema-ir/src/lib.rs`` 的 ``PROTOCOL``）
   * - 输入与输出
     - 输入为任务名与一个 JSON 对象；输出为一个符合任务模式的 JSON 对象

请求格式
--------

每次请求由两条消息组成：

- **system**：固定的系统提示，即 ``cinema-ir`` 中的 ``SYSTEM_PROMPT``，要求模型只输出一个 JSON 对象、只使用请求中给出的模型、LoRA、资产与参考。
- **user**：任务名、协议版本与输入 JSON，由 ``cinema_ir::user_message`` 生成：

.. code-block:: text

   【任务】C01 Prompt Engineering
   【协议】cinema9b/v0.2
   【输入】
   {"user_level":"novice","request_text":"...","target":{...},"family_card":{...},"references":[...],"dialogue":[...],"constraints":{...}}

生成参数：

.. list-table::
   :header-rows: 0
   :widths: 24 76

   * - 聊天模板
     - Qwen3.5 聊天模板，``enable_thinking=false``
   * - 停止标记
     - ``<|im_end|>``
   * - 解码
     - 默认贪心解码；评测与生产使用同一设置
   * - 输出长度
     - 最长约 12,000 个标记（C12 的制作计划最长）
   * - 上下文
     - 输入最长约 19,000 个标记（C12 的输入含注册库摘要），推理端上下文不少于 32,768

任务
----

.. list-table::
   :header-rows: 1
   :widths: 10 22 68

   * - 编号
     - 任务
     - 输出
   * - C01
     - Prompt Engineering
     - 目标模型的提示词：MiniMax H3 为六段式文本（文本格式或 H3PromptSchema 字段），其他家族按各自的提示词方言（自然语言、标签、编辑指令、音乐标签等）
   * - C02
     - Screenwriting
     - 场景剧本：动作、台词与节奏
   * - C03
     - Storyboarding
     - 分镜：镜头序列、景别、机位与时长
   * - C04
     - Visual Composition
     - 构图：主体位置、视线、前后景与画面平衡
   * - C05
     - Blocking
     - 动线：人物起止位置、移动路径、视线目标与时间点
   * - C06
     - Cinematography
     - 摄影方案：镜头、焦段、运动与布光
   * - C07
     - Continuity
     - 连贯性：跨镜头的服装、道具、方向与光线一致性
   * - C08
     - Editorial Planning
     - 剪辑规划：剪辑点、转场与节奏
   * - C09
     - Audio Direction
     - 声音设计：对白、拟音、环境声与音乐的安排
   * - C10
     - Director Review
     - 导演评审：问题清单与修改意见
   * - C11
     - Model Composition
     - 在候选集合中选择基础模型、任务模式与 LoRA 组合，给出拒绝理由；权重与采样参数由编译器解析
   * - C12
     - Production Planning
     - 完整制作计划：阶段、镜头与配方；执行图由编译器从配方的输入输出推导

C01 的输入
----------

.. list-table::
   :header-rows: 1
   :widths: 22 78

   * - 字段
     - 含义
   * - ``user_level``
     - 用户层级：``novice``\ （新手）、``creator``\ （创作者）、``director``\ （导演）、``technical``\ （技术）、``brief``\ （完整请求）
   * - ``request_text``
     - 用户的原始表述
   * - ``target``
     - 目标家族与模式，如 ``{"family": "minimax-h3", "mode": "ref2va", "output_format": "text"}``\ ；省略 ``output_format`` 时 H3 输出 H3PromptSchema 字段
   * - ``family_card``
     - 目标家族的能力卡片（模式、画布、提示词方言、LoRA 上限、许可）；取自注册库，即 ``FamilyDescriptor::card()``
   * - ``references``
     - 参考图，按顺序编号为 ``<Picture 1>``、``<Picture 2>`` …，每项含 ``asset_id``、``kind``、``description``、``slot``
   * - ``dialogue``
     - 台词，每项含 ``speaker`` 与 ``line``
   * - ``constraints``
     - 约束：画幅、时长、分辨率、是否在片段内配乐等

MiniMax H3 的三种模式都需要参考图：``ref2va`` 使用人物、场景、道具或关键帧参考；``fl2va`` 使用首帧（可选尾帧）；``hybrid`` 使用首帧加其他参考。请求不带参考图时，模型仍会在提示词中引用 ``<Picture N>``，校验器会报告“参考图未发送”。

示例（新手层级，H3 文本格式；``family_card`` 省略，由调用方补全）：

.. code-block:: json

   {
     "user_level": "novice",
     "request_text": "A rainy night street. A delivery rider stops under a neon sign, checks the phone, then smiles and rides off.",
     "target": {"family": "minimax-h3", "mode": "ref2va", "output_format": "text"},
     "references": [
       {"asset_id": "ref_1", "kind": "character", "description": "A 30-year-old delivery rider in a yellow rain jacket and black helmet.", "slot": "<Picture 1>"},
       {"asset_id": "ref_2", "kind": "location", "description": "A narrow street at night, wet asphalt, a pink neon sign above a noodle shop.", "slot": "<Picture 2>"}
     ],
     "dialogue": [{"speaker": "Rider", "line": "Almost there."}],
     "constraints": {"aspect_ratio": "16:9", "duration_sec": 8, "score_in_clip": false}
   }

H3 文本格式的输出为 ``{"target_model": "minimax-h3/ref2va", "format": "text", "prompt": "subject_definitions: ..."}``\ ，``prompt`` 即可直接提交给 H3 的六段式提示词。

解码与输出上限
--------------

调用 Cinema-9B 时使用贪心解码，不加重复惩罚，``max_tokens`` 取该任务的输出上限；回答的结束原因为 ``length``\ （达到上限）时，以 ``repetition_penalty: 1.05`` 重新请求一次。全量施加重复惩罚会使模型回避重复使用已定义的标识符，只在达到上限时重试则能挽回大部分重复循环的输出，依据见 :doc:`v02-record` 的“重复惩罚试验”。各任务的上限约为 V0.2 训练示范最长长度的 1.5 倍（以 1,024 为单位向上取整，至少 2,048），定义在 ``cinema_ir::decode``：

.. list-table::
   :header-rows: 1

   * - 任务
     - C01
     - C02
     - C03
     - C04
     - C05
     - C06
     - C07
     - C08
     - C09
     - C10
     - C11
     - C12
   * - 上限（标记）
     - 10,240
     - 6,144
     - 11,264
     - 2,048
     - 6,144
     - 4,096
     - 11,264
     - 7,168
     - 9,216
     - 3,072
     - 2,048
     - 16,384

C12 的输入较长，上限取 16,384，使输入与输出之和不超过 40,960 个标记的上下文。

输出的后续处理
--------------

.. list-table::
   :header-rows: 1
   :widths: 14 86

   * - 任务
     - 处理
   * - 全部
     - JSON 解析（严格解析失败时尝试从文本中提取对象）与 Cinema Validator 校验；校验错误阻止执行，警告随结果记录
   * - C01
     - 文本格式直接使用 ``prompt``\ ；H3PromptSchema 字段由 ``cinema_ir::h3::render`` 渲染为六段式文本
   * - C11
     - ``cinema_ir::compile::resolve_selection`` 解析为具体权重、采样参数与画布数值，并在提示词中插入 LoRA 激活词
   * - C12
     - 编译器从配方的输入输出推导数据依赖，生成执行图；模型只给出控制依赖

当前的使用方式
--------------

推理平台 kLLM 已支持 Cinema-9B：基座常驻，多个适配器按请求的 ``model`` 字段选择，接口与 OpenAI 兼容。Cinema Forge 的评测任务经由该接口批量生成并评分（配置 ``[inference]``\ ，见 :doc:`forge` 的“评测”）；Model test 页供人工试用，目前仍使用控制台自带的测试服务（见 :doc:`forge` 的“模型试用”）。CinemaOS 的编排层同样通过推理平台的接口调用 Cinema-9B，自身不加载模型。

在 Model test 页试用：

1. 选择模型：基座、某次训练的最终适配器或中间检查点。
2. 选择来源：

   - **Held-out sample**：从保留评测集中取一条样本，可按生成器（含真实用户请求）与用户层级筛选，页面同时保留教师示范供对照；
   - **Compose a C01 request**：选择目标家族、模式、输出格式、用户层级、画幅与时长，填写请求文字、参考图（每行 ``kind: description``\ ）与台词，生成输入 JSON；
   - **Edit the input JSON**：直接编辑输入。

3. 点击 Run，查看实时输出、首个标记时间、预填充与解码速度，以及结构化检查结果（JSON 解析、校验错误与警告、字段结构、渲染后的提示词或解析后的选择）。

同样的操作可以通过接口完成：

.. code-block:: sh

   # Start a test; the response carries the test ID.
   curl -s -X POST -H "Authorization: Bearer $FORGE_KEY" -H "Content-Type: application/json" \
     -d '{"model": "<run-id>", "task": "C01", "input": {...}, "max_new_tokens": 8192}' \
     "$FORGE_URL/api/v1/test/runs"

   # Poll its events (loading, start, tick, done, check, end).
   curl -s -H "Authorization: Bearer $FORGE_KEY" "$FORGE_URL/api/v1/test/runs/<test-id>?since=0"

部署规格
--------

在推理平台上提供 Cinema-9B 时，需要满足以下规格。

.. list-table::
   :header-rows: 1
   :widths: 22 78

   * - 项目
     - 规格
   * - 基座
     - Qwen3.5-9B，架构 ``Qwen3_5ForConditionalGeneration``\ （``model_type`` 为 ``qwen3_5``\ ）；32 层，线性注意力（Gated DeltaNet）与全注意力按 3:1 交替；含视觉编码器，Cinema-9B 只使用文本输入
   * - 适配器
     - PEFT LoRA，秩 64，``lora_alpha`` 128；作用于 ``language_model`` 每层的 ``self_attn``\ （q/k/v/o_proj）、``linear_attn``\ （in_proj_qkv、in_proj_z、out_proj）与 ``mlp``\ （gate/up/down_proj）；文件为 ``adapter_config.json`` 与 ``adapter_model.safetensors``\ （约 613 MB）
   * - 文件位置
     - Forge 数据目录下 ``runs/<run>/adapter/``\ （最终适配器）与 ``runs/<run>/checkpoint-<step>/``\ （中间检查点）
   * - 加载方式
     - 两种均可：基座常驻、多个适配器按模型名热切换（便于同时比较版本与检查点）；或把每个版本合并为独立的完整权重
   * - 接口
     - OpenAI 兼容的 ``/v1/chat/completions``\ ；流式输出，每个数据块携带 ``usage``\ （用于测量首个标记时间与解码速度）；支持 ``chat_template_kwargs``\ （``enable_thinking=false``\ ）；支持 JSON 输出约束时优先启用
   * - 生成参数
     - 停止标记 ``<|im_end|>``\ ，默认贪心解码，最大输出约 12,000 个标记，上下文不少于 32,768

合并权重的方法（PEFT）：

.. code-block:: python

   import torch
   from transformers import AutoModelForImageTextToText, AutoTokenizer
   from peft import PeftModel

   base = AutoModelForImageTextToText.from_pretrained(BASE_DIR, dtype=torch.bfloat16)
   merged = PeftModel.from_pretrained(base, ADAPTER_DIR).merge_and_unload()
   merged.save_pretrained(OUT_DIR)
   AutoTokenizer.from_pretrained(BASE_DIR).save_pretrained(OUT_DIR)

参考实现
--------

Forge 的 Model test 与本地评测方式（``backend: "local"``\ ）使用 Hugging Face transformers 的 ``generate()`` 加 PEFT（transformers 5.27、PEFT 0.22、PyTorch 2.14，BF16，SDPA 注意力，线性注意力使用 flash-linear-attention 内核）。该实现没有 CUDA Graph、分页 KV 缓存与连续批处理，一次只处理一个请求；在与训练任务共用一张 96 GB 显卡时，单条请求的解码速度约为每秒 17–18 个标记。这一数字只用于功能验证，不代表模型在推理平台上的速度。经由 kLLM 时，同一组 751 条评测提示的卡时约为本地方式的十分之一，评分结果一致，见 :doc:`v02-record` 的“推理方式对比”。
