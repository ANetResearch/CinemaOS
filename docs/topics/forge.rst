训练控制台 Cinema Forge
=======================

Cinema Forge 是 Cinema-9B 的训练控制台：一个以 Rust 编写的网页服务，在同一进程中提供网页界面与 JSON 接口（``/api/v1``）。它负责注册库构建、训练数据集构建、训练任务与评测任务的调度，并保存全部记录。网页界面供研究人员查看与操作；接口供后续开发与自动化使用，两者能力一致。

本章说明 V0.1 阶段的实现；任务协议见 :doc:`cinema-9b`，数据构造方法见 :doc:`datasets`，校验规则见 :doc:`cinema-ir`。

组成
----

.. list-table::
   :header-rows: 1
   :widths: 28 72

   * - 组件
     - 职责
   * - ``cinema-ir``\ （Rust 库）
     - 家族描述与注册协议的数据类型；H3PromptSchema 到六段式文本的渲染；Cinema Validator（C01–C12 的确定性校验）；确定性解析（LoRA 强度到权重、采样步数、画布与帧数）
   * - ``cinema-forge``\ （Rust 服务）
     - 网页界面与接口；SQLite 记录；计算卡分配；教师模型客户端；注册库构建；数据集构建；训练与评测任务的子进程管理；评测评分
   * - ``cinema-model/training/sft.py``
     - LoRA 监督微调，由控制台作为子进程启动（单卡或 torchrun 多卡）
   * - ``cinema-model/training/generate.py``
     - 评测集生成，由控制台作为子进程启动；评分由控制台以 Cinema Validator 完成
   * - ``cinema-datasets/tasks/``
     - 教师示范模板（C01–C12、反向构造与一致性检查）
   * - ``cinema-datasets/seeds.yaml``
     - 种子词表：题材、形式、场景、年代、人物、事件、情绪、视觉风格、时间、天气、产品

数据集构建
----------

每条样本按以下顺序产生：

1. 由构建种子确定性地生成规格（任务、种子组合与任务参数）。同一构建参数总是得到同一规格列表，因此中断后可以续跑：已完成的规格记录在 ``done.txt`` 中并被跳过。
2. 以模板调用教师模型，得到完整示范（请求与输出）。
3. 程序后处理：C11 与 C12 的候选集合与注册库摘要由程序从注册库生成，教师只能从中选择；LoRA 只给出强度档位（low、recommended、high），数值由注册库的权重范围换算；帧数由家族的帧数规则计算。
4. Cinema Validator 校验；未通过时请教师按错误清单修复一次，再次校验；仍未通过则记入 ``rejects.jsonl``，不进入训练集。
5. C01 另做反向构造：由完整请求写出普通用户、短剧创作者、专业导演与技术创作者四种输入，再由一致性检查剔除含有无依据新增内容的变体。

评测集在每个生成器内确定性地选取：种子按其编号的哈希排序，前 max(配额 × eval_percent, eval_min) 个种子划入评测集（默认 3%，并保证 C11、C12 各至少 120 个种子，C01 的两个生成器各至少 40 个，其余各至少 50 个）。同一种子的全部变体只属于训练集或评测集之一。样本以 JSONL 保存，每行包含 ``messages``\ （系统、用户、助手三条消息）、结构化的 ``input`` 与 ``output``，以及 ``meta``\ （是否修复、警告、H3 渲染文本、确定性解析结果）。

默认配额如下（V0.2，约 2.6 万条样本）。C01 的每个种子最多产生五条样本（完整请求与四种用户层级）。V0.1 的配额为 C01_h3 600、C01_generic 500、C02–C10 各 330、C11 2400、C12 1300。

.. list-table::
   :header-rows: 1
   :widths: 30 20 50

   * - 生成器
     - 种子数
     - 说明
   * - C01_h3
     - 1100
     - MiniMax H3 的 ref2va、fl2va 与 hybrid；H3PromptSchema 输出
   * - C01_generic
     - 1000
     - 其余家族的提示词方言（自然语言、标签、编辑指令、音乐标签与描述）
   * - C02–C10
     - 各 800
     - 剧本、分镜、构图、动线、摄影、连贯性、剪辑、音频与评价
   * - C11
     - 6000
     - 在候选集合中选择基础模型、任务模式与 LoRA 组合，并列出拒绝理由
   * - C12
     - 5000
     - 完整制作计划：阶段、镜头与配方；执行图由编译器生成（见 :doc:`cinema-ir`）

协议升级后，已有数据集可以用 ``cinema-forge migrate --from <数据集> --name <新名称>`` 转换为当前协议并登记为新数据集：C12 去掉模型书写的执行图，把编译器无法推出的同阶段依赖写入 ``after``；全部消息按当前协议重建，家族卡片按当前注册库刷新，样本重新校验，未通过者写入 ``rejects.jsonl``。``--drop-c01-family`` 可剔除家族描述更正前生成的 C01 样本。

训练
----

V0.1 为纯文本监督微调：基座为 Qwen3.5-9B（BF16），冻结视觉编码器，对语言模型的注意力、线性注意力与前馈层的线性投影施加 LoRA（默认秩 64、缩放系数 128）；损失只在助手回复的标记上计算，并以分块方式计算输出层，避免整段词表概率占用显存。默认最大序列长度为 20480 个标记（C12 的输入含注册库摘要，单条样本可达约 19000 个标记），短样本按每个微批次 24576 个填充标记合批。多卡训练使用 torchrun，梯度在每个优化步按全局有效标记数归一化后同步。

训练进程写出 ``metrics.jsonl``\ （每个优化步的损失、学习率、吞吐与显存，以及定期的评测损失），控制台据此绘制损失曲线；最终适配器保存在运行目录的 ``adapter/`` 下。

评测
----

评测任务在保留评测集上按生成器分层抽样，分别以基座与训练后的适配器生成，然后由控制台评分。默认使用贪心解码，最大生成长度 12288 个标记；``counts`` 按任务指定抽取条数（如 ``{"C01": 120, "C11": 120, "C12": 120, "*": 50}``，C01 的条数平均分配到各生成器与层级），同一数据集与同一 ``counts`` 总是得到相同的评测提示，可作为固定评测集跨版本使用；请求体的 ``generation`` 字段可指定采样参数（``do_sample``、``temperature``、``top_p``、``top_k``、``repetition_penalty``、``seed``），``batch_tokens`` 指定每个生成批次的填充标记预算。评分项：

- JSON 有效率（严格解析与容错解析）；
- Cinema Validator 通过率与每条输出的平均错误数；
- C11 与教师选择的一致性：基础模型一致率与 LoRA 集合的 Jaccard 相似度。

计算卡与进程
------------

控制台只使用配置中允许的计算卡；一张卡只有在空闲显存与利用率满足阈值时才被视为可用，并为其他使用方保留固定的显存余量（子进程以 ``FORGE_MEM_CAP_GIB`` 限制自身显存）。没有可用计算卡时任务等待，不抢占、不终止任何已有进程。

训练与评测子进程各自运行在独立的进程组中，控制台记录进程组编号；取消任务只向该进程组发送信号。服务重启后，控制台按记录的进程组编号重新接管仍在运行的任务，并自动续跑被中断的数据集构建。

部署
----

部署配置的示例见 ``deploy/forge.example.toml``。访问密钥与教师模型密钥只保存在权限为 0600 的密钥文件中，不进入配置文件与代码仓库。私有格式参考与示例（如 H3 提示词示例）放在数据目录的 ``private/exemplars/`` 下，同样不进入代码仓库。

.. code-block:: text

   cinema-forge --config forge.toml scan       # 扫描本地模型库，写出基础模型清单
   cinema-forge --config forge.toml registry   # 由本地清单与目录快照构建注册库
   cinema-forge --config forge.toml plan       # 只列出数据集构建规格，不调用教师
   cinema-forge --config forge.toml serve      # 启动网页界面与接口

接口
----

所有接口返回 JSON；除健康检查外均需鉴权（请求头 ``Authorization: Bearer <访问密钥>`` 或登录后的会话 Cookie）。

.. list-table::
   :header-rows: 1
   :widths: 10 40 50

   * - 方法
     - 路径
     - 说明
   * - GET
     - ``/api/v1/health``
     - 健康检查（无需密钥）
   * - GET
     - ``/api/v1/overview``
     - 服务、注册库、计算卡、任务与教师用量概览
   * - GET
     - ``/api/v1/gpus``
     - 计算卡状态与使用策略
   * - GET
     - ``/api/v1/families``、``/api/v1/families/{id}``
     - 模型家族描述与提示词方言卡片
   * - GET
     - ``/api/v1/registry``、``/api/v1/registry/entries/{id}``
     - 注册库条目（可按家族、类型、可用性、状态与名称筛选）
   * - POST
     - ``/api/v1/registry/build``
     - 重建注册库
   * - GET、POST
     - ``/api/v1/datasets``
     - 数据集列表；新建数据集构建
   * - GET
     - ``/api/v1/datasets/{id}``、``.../samples``、``.../rejects``
     - 数据集统计、样本与被拒绝的示范
   * - GET
     - ``/api/v1/jobs``、``/api/v1/jobs/{id}``、``.../log``、``.../metrics``
     - 任务列表、详情、日志与指标
   * - POST
     - ``/api/v1/jobs/{id}/cancel``、``/api/v1/jobs/{id}/resume``
     - 取消任务；续跑数据集构建
   * - GET、POST
     - ``/api/v1/runs``
     - 训练任务列表；新建训练
   * - GET、POST
     - ``/api/v1/evals``
     - 评测报告；新建评测
   * - POST
     - ``/api/v1/validate``
     - 对任意输出运行 Cinema Validator
   * - POST
     - ``/api/v1/compile/h3``
     - 将 H3PromptSchema 渲染为六段式文本
   * - POST
     - ``/api/v1/resolve/selection``
     - 将 C11 选择解析为权重、采样与画布数值
