Music Map 与能量曲线
====================

设计原文第三章提出以音乐结构指导剪辑：音乐不是成片最后铺上的一层，而是剪辑节奏的骨架之一。Music Map 是 CinemaOS 对一段音乐的结构化理解，包括节拍、小节、乐句、段落、和声、分轨活动、能量与张力；五条能量曲线则把音乐、叙事与画面放到同一时间轴上，由剪辑算法共同使用。

本章依据调研报告 D（见 :doc:`/research/index`）。公式中的权重与阈值都是初值，须以内部听评标定。

分析工具
--------

需要模型的分析（节拍、段落、分轨、和弦）以 ``audio.analyze`` 与 ``audio.separate`` 任务提交给 kLLM；信号处理类特征（谱通量、HPSS、chroma、响度、静音）由 CinemaOS 本地计算。所选组件均为可商用许可。

.. list-table::
   :header-rows: 1
   :widths: 22 48 30

   * - 信息
     - 组件
     - 许可
   * - 节拍与强拍
     - Beat This!
     - MIT
   * - 功能段落与标签
     - All-In-One
     - MIT
   * - 分轨
     - Demucs v4（htdemucs_ft）
     - MIT
   * - 和弦
     - BTC
     - MIT
   * - 速度与调的交叉验证
     - ACE-Step 1.5 的音频理解
     - MIT
   * - 谱通量、起音、HPSS、chroma、自相似
     - librosa（本地）
     - ISC
   * - 响度、真峰值、静音
     - FFmpeg ebur128 与 silencedetect、pyloudnorm（本地）
     - LGPL / MIT

不进入交付链路的组件：madmom 的模型文件、essentia 及其模型、SheetSage2（均为非商用或 AGPL）。madmom 的 DBN 算法代码可以使用。kLLM 暂未提供上述模型时，网格退回到 librosa 的动态规划节拍跟踪与 Foote 新颖度分段，并在 Music Map 中标记为低置信。

网格与特征
----------

- **节拍与强拍**：取 Beat This! 的结果，用 All-In-One 交叉检验，两者相差超过 70 ms 的位置标为低置信。
- **小节**：相邻强拍之间为一小节；拍号取众数，局部变拍单独记录。
- **乐句**：以 4 或 8 小节为候选长度，在小节同步的 chroma 与 MFCC 自相似矩阵上计算 Foote 新颖度，在候选边界附近取峰；有和弦时以终止式加分。
- **段落**：取 All-In-One 的功能段落（intro、verse、chorus、bridge、outro）。
- **调与和弦**：BTC 和弦序列与 chroma 模板相关，与 ACE-Step 的调式结果投票；和弦换算为罗马数字级数。
- **和声张力**：以 Tonal Interval Space 的不协和与调距为实用代理，结合 spiral array 的 tensile strain 与 cloud diameter。
- **乐器进出**：按分轨计算短时响度，越过阈值并保持至少一拍记为进入或退出，时间吸附到最近的节拍。
- **响度**：按 EBU R128 与 ITU-R BS.1770 计算瞬时、短时与整合响度、响度范围与真峰值。

数据格式
--------

Music Map 以 JSON 存储，模式标识为 ``cinemaos.musicmap/1``。时间以秒为单位，相对于音频第一个采样点；曲线统一按 10 Hz 采样；0–1 的量已归一，原始单位写在字段名中。

.. code-block:: json

   {
     "schema": "cinemaos.musicmap/1",
     "asset": {"id": "cue_03_v2", "sha256": "...", "sample_rate": 48000, "duration_s": 182.4,
               "origin": {"generator": "acestep-v15-xl-turbo", "seed": 7, "license_class": "A"}},
     "global": {"tempo_bpm": 96.0, "meter": {"numerator": 4, "denominator": 4},
                "key": {"tonic": "C", "mode": "major"},
                "loudness": {"integrated_lufs": -14.2, "lra_lu": 7.1, "true_peak_dbtp": -1.2},
                "requested_vs_detected": {"bpm": [96, 96.0], "key": ["C major", "C major"], "pass": true}},
     "grid": {"beats": [], "bars": [], "phrases": [], "sections": [], "tempo_changes": [], "meter_changes": []},
     "harmony": {"key_changes": [], "chords": []},
     "stems": {"set": ["vocals", "drums", "bass", "other"], "activity": {}},
     "events": {"onsets": [], "accents": [], "stem_events": [], "silences": []},
     "curves": {"t0": 0.0, "hz": 10, "loudness_shortterm_lufs": [], "spectral_flux": [],
                "onset_density_per_s": [], "percussive_ratio": [], "stem_activity": {},
                "tension": {"combined": []}, "music_energy": [], "music_energy_slope": []},
     "edit_hints": {"cut_candidates": [], "builds": [], "drops": []}
   }

``edit_hints.cut_candidates`` 是剪辑算法使用的候选剪点，按层级给出默认显著度：段落 1.00、乐句 0.90、强拍 0.70、节拍 0.45、半拍 0.25、不在节拍上的强起音 0.20。

**质量门**：检测到的速度与请求相差不超过 2%；调与请求一致（关系调视为部分通过）；节拍置信度中位数不低于 0.8；真峰值不超过 −1 dBTP；没有意外的长静音。音乐模型不保证所请求的速度与调，因此每条生成的音乐都要过质量门，不通过则重新生成或局部改写（Repaint）。

音乐能量
--------

逐帧（10 Hz）计算响度 :math:`\ell`、起音密度 :math:`d`、谱通量 :math:`f`、分轨活跃度 :math:`s`、打击乐比例 :math:`p`、张力 :math:`\tau`、亮度 :math:`b` 与段落先验 :math:`\sigma`\ （副歌或 drop 0.8、bridge 0.6、verse 0.5、intro 与 outro 0.3），各项先映射到 0–1。响度一项一半取绝对锚点、一半取全片音乐库内的分位数，使不同乐曲的能量可以相互比较。

.. math::

   e(t)=0.30\,\ell+0.15\,d+0.15\,f+0.15\,s+0.10\,p+0.05\,\tau+0.05\,b+0.05\,\sigma,\qquad
   E(t)=\operatorname{clip}\big(G_{\sigma_g}*e\big)(t)

:math:`G` 为零相位高斯核，宽度为半拍。响度与起音频率是唤醒度的主要贡献项，因此初值加大了这两项的权重。由此派生：

- 按节拍、小节、乐句求平均，得到 ``E_beat``、``E_bar``、``E_phrase``；
- 斜率 :math:`E'(t)`；
- **积累段**：至少连续两小节 :math:`E'>0` 且累计增量不小于 0.25；
- **爆发点**：强拍处一拍内能量跃升不小于 0.3。

权重以内部听评的连续唤醒度标注做带非负约束的回归拟合。

五条曲线
--------

剪辑使用五条统一为 10 Hz、0–1 的曲线：

.. list-table::
   :header-rows: 1
   :widths: 20 45 35

   * - 曲线
     - 含义
     - 来源
   * - 叙事情绪 N(t)
     - 故事在此刻的情绪强度
     - Story Bible 的情绪曲线，由导演台给出
   * - 音乐能量 M(t)
     - 上文的 E(t)
     - Music Map
   * - 目标剪辑密度 D(t)
     - 此刻希望的剪切频率
     - 由其他曲线与导演的对位声明计算
   * - 视觉运动 V(t)
     - 画面中的运动量
     - 样片阶段的光流与帧差分析
   * - 信息密度 I(t)
     - 观众此刻需要理解的信息量（对白、文字、新角色、新空间）
     - 剧本与样片标注

导演可以声明 **对位**：对位强度 :math:`\rho(t)\in[0,1]`\ （0 为服从音乐，1 为完全由导演指定）与同步方向 :math:`s(t)\in\{+1,0,-1\}`\ （踩点、自由、刻意避开强拍）。例如在渐强段内保持长镜头，就是有意让剪辑密度与音乐能量反向。

剪点对齐：E²-DP
---------------

E²-DP（弹性、能量自适应、允许对位的动态规划）把按故事顺序排列的镜头放到音乐网格上。目标密度与目标镜头长度为：

.. math::

   D^*(t)=\operatorname{clip}\Big((1-\rho)\big[a_M M+a_N N+a_V V-a_I I+b\big]+\rho\,C(t)\Big),\qquad
   L^*(t)=L_{\max}\,(L_{\min}/L_{\max})^{D^*(t)}

其中 :math:`C(t)` 为导演显式给定的密度；默认 :math:`a_M=0.5`、:math:`a_N=0.2`、:math:`a_V=0.2`、:math:`a_I=0.3`、:math:`b=0.1`，:math:`L_{\min}=0.6` 秒，:math:`L_{\max}=12` 秒。信息密度高时降低剪辑密度，留出理解时间。音乐锁定强度 :math:`\lambda(t)=\lambda_{\text{mode}}(1-\rho)(0.6+0.4M)`：能量越高踩点越紧，对位时放松。

状态 :math:`F[i][k]` 表示前 :math:`i` 个镜头排好、第 :math:`i` 个镜头结束于候选剪点 :math:`\tau_k` 时的最优得分。单镜头得分由以下几项组成：

- 剪点的网格显著度（按同步方向取正、零或反拍奖励）；
- 镜头长度与能量目标长度 :math:`L^*` 的对数偏差，以及与镜头自身首选时长的偏差；
- 镜头内事件点（撞击、揭示、动作峰）与音乐重音的对齐，入点在余量内以帧为步长搜索；
- 推广自 BEAT 的能量奖励；
- 对白约束：剪点落在词内部且未声明 J cut 或 L cut 时不允许；
- 弹性偏移：每个音乐候选点派生前后两帧以内的偏移副本，吸收运动峰与节拍之间的小错位。

音乐优先模式下，最后一个剪点须落在乐曲或乐句终点。复杂度为镜头数、候选数、时长窗口与入点搜索步数之积；100 个镜头、5 分钟的片子在单核上为秒级。

算法分两级：粗级把场景对齐到段落与乐句，场景转换优先落在乐句或段落边界；细级在每个乐句内排布单个镜头。蒙太奇与预告片中镜头不按故事顺序，改用 BEAT 式束搜索从素材池中挑选，匹配分数使用可商用的音频与视觉嵌入。

不同音乐模式下 :math:`\lambda_{\text{mode}}` 的取值与操作顺序见 :doc:`audio`；剪辑室如何使用 E²-DP 的结果见 :doc:`editing-room`。
