项目存储与版本
==============

设计原文 4.2 节要求类似 Git 的非破坏式版本管理：所有素材不可变，时间轴可以反复修改，重新生成某个镜头不能覆盖原始素材。CinemaOS 以“事件溯源的项目状态 + 内容寻址的媒体存储 + 版本图”实现这一要求。

内容寻址存储（CAS）
-------------------

- 所有媒体与大对象（图片、视频、音频、OTIO 文档、Virtual Set 场景文件、生成配置快照）按 SHA-256 存放于 ``cas/sha256/<前两位>/<次两位>/<完整哈希>``，写入后只读。
- 同一内容只存一份；引用计数由元数据库维护，清理只针对未被任何版本引用、且超过保留期的对象。
- 模型权重不进入项目 CAS，而是通过 Registry 以只读方式引用共享模型库中的原始文件，避免复制。

事件溯源的项目状态
------------------

项目状态由追加写入的事件日志构成，任何状态都可以通过重放事件得到。

.. code-block:: text

   events(
     seq          INTEGER PRIMARY KEY,   -- 全局顺序
     ts           REAL,                  -- UTC 时间戳
     project      TEXT,
     actor        TEXT,                  -- director / editor / runtime / human / reviewer
     type         TEXT,                  -- 例如 ShotSpecCreated、TakeIngested、EditCommitted
     subject      TEXT,                  -- 被操作对象的 ID
     payload      JSON,
     causation    INTEGER,               -- 触发本事件的决策或事件
     decision     TEXT                   -- 关联的决策 ID（见经验库）
   )

在事件日志之上维护若干物化视图（Projection），例如角色表、场景表、ShotSpec 表、Take 表、任务队列与剪辑版本表。视图可以随时由事件日志重建。

第一代采用单机 SQLite（WAL 模式）作为事件日志与视图的存储；存储层通过接口抽象，多主机部署时可切换为 PostgreSQL，与设计原文 5.2 节一致。

版本图
------

剪辑版本、Story Bible、Visual Bible、Music Map 均以“提交”的方式保存：

- 每个提交记录内容哈希、父提交、作者（决策 ID）、说明与时间；
- 命名引用指向某个提交，例如 ``edit/assembly``、``edit/rough``、``edit/fine``、``edit/lock``、``music/temp``、``music/final``；
- 分支用于并行尝试，例如同一场戏的两种剪法；比较与回退只需移动引用。

工程目录
--------

.. code-block:: text

   <project>/
   ├── project.sqlite          事件日志与物化视图
   ├── cas/                    内容寻址的不可变对象
   ├── refs/                   命名引用（文本文件，内容为提交哈希）
   ├── exports/                面向人工查看的导出（OTIO、EDL、预览成片），可随时重建
   └── master/                 交付包（见下）

交付包
------

与设计原文一致，最终交付除成片外还包括：

- 可重新编辑的时间轴（OTIO，附 EDL 导出）；
- 全部原始素材与资产（以 CAS 清单形式列出）；
- 每条素材的模型、LoRA、权重、种子、工作流与参数；
- 每一次导演与剪辑决策及修改记录；
- 独立的音乐、对白、音效、环境声分轨。
