这次我理解你的目标了。我们需要设计的不是一个以推理效率为目标的 Router，而是一套**质量优先、算力密集型、能够自主反复创作的离线 AI 电影工作站**。

可以把8张 RTX PRO 6000 理解为一个全天候工作的虚拟电影制作团队。它不断进行剧本推敲、视觉资产制作、分镜设计、不同机位拍摄、素材筛选、重新拍摄、剪辑、配乐、调色，直到形成一部足够好的作品。

这里最重要的观念转变是：

| 普通 AI 视频生成系统   | 我们要构建的系统                   |
| -------------- | -------------------------- |
| Prompt → Video | Prompt → Production → Film |
| 一次生成           | 反复生成、反复创作                  |
| 一个分镜生成一段视频     | 一个叙事事件生成多个机位、多条素材          |
| 视频生成完再配乐       | 音乐、叙事、画面共同驱动制作             |
| 固定模型及工作流       | 持续切换模型、LoRA、工作流            |
| 以减少推理次数为目标     | 以充分利用算力提高作品质量为目标           |
| 失败则重新生成        | 失败也可能成为可用的局部素材             |
| 模型决定画面         | 导演与剪辑逻辑决定最终画面              |

我甚至建议将之前的 GenRouter 升级为 **Generative Production Policy（GPP，生成式制作策略模型）**。

因为它需要学习的不只是选择哪个 LoRA，而是：在当前制作状态下，**下一步应该做什么，才能让最终作品变得更好。**

# **一、重新理解电影制作：生成素材不等于生成电影**

我深入查阅了电影剪辑理论和一些计算机辅助电影剪辑研究，发现一个对我们尤其重要的概念：

**Coverage（镜头覆盖）。**

传统电影拍摄并不是导演按照最终电影的剪辑顺序，只拍摄刚刚够用的素材。通常会先拍摄一个完整的主镜头，再从多个角度重复拍摄同一段表演，最后由剪辑师决定如何重新组织这些素材。

[image](https://www.google.com/s2/favicons?domain=https://human.libretexts.org\&sz=32)

Humanities LibreTexts



这与你说的反复分镜、切换角度非常接近。

## **1.1 同一个事件，应该生成多个不同机位**

假设剧情是：一位工程师深夜工作，突然发现实验取得突破，难以置信地望着屏幕。

[Charalambos Rotsides - Computer | Software | Machine Learning Engineer](https://images.openai.com/static-rsc-4/eyTP7nWCj4VLRFykKlT8lMC52Piq_8MiGI79294hiOXB41wI9PxfV5IrQpbs9upt1MkVc5x894b0f-yOLWPab0t4J1Ls4U3HqbvsSdjBtWQLf08z8MR_0jpDsuf1KBZvS_CYtnQqaUW6aiXaKeHhXiLKHKaFuGlxbs0D9YAidX0?purpose=inline)

**A · Master Shot**

全景：建立空间和人物位置

[AI Business Transformation: Key Lessons from Microsoft, Lenovo, Mercedes-Benz by Virtasant](https://images.openai.com/static-rsc-4/qtmXlzrrOzhQS00EQVWJ-R81cXY1SWs_O7wb71YlToPtgbvgWsjFRBVTcHa1StME8AV2VJqAKiOn1Q7d6P8Gd-2fuSka03_YckyLxiNFyuyEWfLFY3bUQEVF6lbmPioLOWu2DJhMBuuS3ap9ORMMD2LzY1bpekK90ZyPz1lIItg?purpose=inline)

**B · Medium Shot**

中景：展示身体动作与表演

[The Hush Protocol | Winter Stories](https://images.openai.com/static-rsc-4/AE8HPvlVdkXdTDdPAe2CLlwjNI7tkvgh7fvOnvqk4hzldHjnWekfgnGt0UAzrWRFwx3nEhx7B8iehSUx3HmruVR0aTYRLzFU9XN9u8hKEKiMjju4dlTXlzulh2_fXVPkVaqUP7f3hE6a8tJ9_PI17_Z0I1gJjh7bnn0B8WwZXtk?purpose=inline)

**C · Close-up**

特写：展示人物情绪变化

[NGRF](https://images.openai.com/static-rsc-4/IewTbo3Rc3NI0inH1fU93fTEHXkDXaTaQ9dMvH7INSfsAq1wv6FxzRmdI-KeqEkCZkJoD8E_iE0Q35tlUCEgD21NOT-ZNOy2cD_S_vhEML-yGRF82AjqDG53A4VEmYOO3bf2CIXYwtda7B1veKqpf894TfmcmFtVE-FcZT0DGw0?purpose=inline)

**D · OTS**

过肩镜头：建立人物与屏幕关系

[La Main D'une Personne Sur Un Clavier D'ordinateur Touche Un | JPG Fond Téléchargement Gratuit - Pikbest](https://images.openai.com/static-rsc-4/R-9xajDdweUZZ3KcRjFuZI_p9SHFzIOokbIDATU5b0G_-EnEl1ol9vO9taAD5oclhlOiPqByDOdKRU1MtDCiS8_n-2WGd6qXsIlHZ7z0G7prSvTo6BHy3EsExuBhSRDExxkpIB3myaxlbx4Sy7Thx317Aa0kHwLeNZiFjY1pyQQ?purpose=inline)

**E · Insert Shot**

插入镜头：手指、键盘和细节

[Homepage | NEI Data Commons](https://images.openai.com/static-rsc-4/1gx6vn-GS74pYSVAkaCNP_uzE6xchR_HDYpJL_k1GUDldzx2APHqn1J-QHEBU-oQCPNnYEUXCe4i7i1s1oPB0JReE0SEHOKjo61zaa4Fgb3J0SNPSxa9gb2nT4T5swDjdmB9mXmF8MaL0zoewt3YwdVZ4fitgdncX94MR5GlWRY?purpose=inline)

**F · Reaction Shot**

反应镜头：强化突破时的情绪

以上图片是不同机位与镜头功能的视觉示意，并非同一场景的实际生成素材。

假设这个事件在最终电影中只占15秒，我们完全可以生成6种机位，每个机位生成3个版本，每个版本8秒。

这样系统就有144秒的候选素材，可以自由选择最有表现力的15秒。

144秒的素材并不是浪费，而是赋予剪辑师创作自由。

## **1.2 拍摄时间轴与剪辑时间轴必须分离**

这是整个系统非常关键的架构设计。

### **Virtual Multi-camera Production**

同一段叙事时间内生成多个机位，再从中挑选画面。

不要让 H3 Director 的一个分段直接等于最终电影的一个镜头。

系统中应当存在三个不同的时间轴：

- **Story Timeline**：故事世界里发生事情的顺序。
- **Production Timeline**：生成素材所需的镜头、机位、模型和拍摄任务。
- **Editorial Timeline**：最终观众看到的画面与听到的声音。

一个叙事事件对应多个生成任务；一个生成任务产生多条素材；同一条素材还可能在最终剪辑中被多次使用。

这才是真正的非线性电影制作体系。

# **二、深入电影剪辑：把剪辑学变成可执行的 Skills**

我觉得应该给导演 Agent 建立一套专业的 **Cinematic Grammar Library（电影语法库）**。

不是简单地告诉 LLM 什么是远景、近景，而是让它理解为什么此时需要远景，为什么下一秒应该切换到另一个人的脸，什么时候应该停留，什么时候应该让声音先于画面出现。

## **2.1 Walter Murch 的剪辑六原则**

奥斯卡获奖剪辑师 Walter Murch 在《In the Blink of an Eye》中提出过著名的 Rule of Six。

Emotion · 情绪

51%

Story · 叙事

23%

Rhythm · 节奏

10%

Eye Trace · 视觉焦点

7%

Screen Direction · 屏幕方向

5%

Spatial Continuity · 空间连续性

4%

Murch 给出的启发式重要性排序，不是经过统计训练得到的固定评分公式。

这个理论很重要，因为它意味着：**电影剪辑首先是一门控制观众情绪的艺术，其次才是画面连续性的技术。**&#x20;

[image](https://www.google.com/s2/favicons?domain=https://blogs.ischool.berkeley.edu\&sz=32)

Walter Murch+2



这也解释了为什么很多 AI 视频虽然每一帧都很好看，但整体缺乏电影感。它们只有视觉质量，没有情绪组织。

我们可以让导演 Agent 针对每一次剪辑明确回答：

- 为什么在这里切换镜头？
- 希望观众此时感受到什么？
- 下一镜头提供了什么新信息？
- 观众的视觉注意力如何被引导？
- 应该让观众看到事件本身，还是看到人物对事件的反应？

## **2.2 景别不是随机切换，而是具有叙事作用**

[Norway, land of adventure, with Oscar Burnham and Ambroise Abondance  – AYAQ](https://images.openai.com/static-rsc-4/23oTHNYb-9DtUI07dGMx25AViA1lbATxk7wqyhNqdCdjT_3Lh_j95anOvot1Gmd9pV1ZXRxEEYTdXGZ5v7dkWv_8XSjZUjIi7S_PhsJXyq6Kttp6BgQspqel5_u6Q03cuC56WnQPNxEq2N3Z736EFKuYgESSlxX3bgEa3Gn1GnQ?purpose=inline)

**Extreme Wide Shot · 大远景**

建立世界、尺度、孤独感、史诗感。适合开场、场景转换及人物与环境的对比。

[About — bash](https://images.openai.com/static-rsc-4/TeoV9ZlayHcxCULqkme38Aub0pVshv8C-vJwk9Grr4wVjfwAirpIebt1F2K_N0unqVhAs96Nrk8VWgp9LI-J1rmEL8IDjLJiRX2Jljji44wjUzey-jRabxDXMOWreIlApiUiG6K_uVj0oEd7c-NccNL5bz2tUtilh9h7AFhokMo?purpose=inline)

**Wide Shot · 全景**

建立空间关系、人物位置和动作方向，避免观众失去空间感。

[Siân Heder to Direct Paramount's 'Tomorrow, And Tomorrow, And Tomorrow' With Boston and LA Shoot Planned for December 2026 | Production List](https://images.openai.com/static-rsc-4/MGfw1g2RPunELdD_K4x4TaSIe25Y1wjj_8uVnOwUUV7Yuljf8EBTlJW17lc9jwwXgE2TzDjX6fK0W7qGHVLxir8nff3AEmwtbJ29WCbB8mKxQZXE3USYBvfzmRcxih1ayibgVKUQP8FOhBGI37gNgQvAxH6IrvZdCqchnuaD3Vk?purpose=inline)

**Medium Shot · 中景**

兼顾表情、动作和环境，适合交互、对话及叙事推进。

[The Beloved (El ser querido) - Recensione: Javier Bardem da Oscar in un film che si non dimentica - Cannes 2026](https://images.openai.com/static-rsc-4/JLN1l7YENA5cTpGiZ_Hk0OrjyDPhZKzy9T9gZAf0iueUPdYCsIUhuf0NFsUGxBtSk4U9KYwBqToAZvWd5hwMv5ny1WNOsVkhysO5sLhJKET0laLYllv_VMHeVmmovG_24WfmqZMGEVEW0wys03hNzy68SQmZFpgdM8UxeLspGo8?purpose=inline)

**Close-up · 特写**

放大人物心理活动，让观众感受到犹豫、恐惧、喜悦和变化。

[Film Review – 57 Seconds (2023) – Films – OutNow](https://images.openai.com/static-rsc-4/aqSMNGXktixDSx4JryC5dXq79WzxLcUQB9HDtSoC63ORNBWOl-OpcedMc6hgPFlWL77PkQrbwNRjr-Tbnnzm1Q6uiXeQyxSDS1n8eo-7uSs9CWfojfKAIKpu1TZ3m0FCXPD-Y-T-X3T4IdtuNHrVX8cViwFmLuk9mG-PV7SuDvk?purpose=inline)

**Extreme Close-up · 大特写**

强调关键物体、细节、动作和心理压力，让观众的注意力高度集中。

例如，在紧张情绪不断上升的场景中，可以逐渐缩小景别：

`远景 → 全景 → 中景 → 特写 → 大特写`

而在紧张结束之后，突然切回远景，就可能获得一种情绪释放的效果。

这种规律比随机选择一个运镜 LoRA 有价值得多。

## **2.3 至少需要内置以下16种剪辑语法**

| 剪辑语法                    | 主要作用         | 系统需要准备的素材  |
| ----------------------- | ------------ | ---------- |
| Shot / Reverse Shot 正反打 | 对话及人物关系      | 双方不同机位     |
| Reaction Cut 反应剪辑       | 强化情绪         | 听者、旁观者表情   |
| Cut on Action 动作剪辑      | 隐藏剪辑点，保持动作连续 | 同一动作的不同角度  |
| Match Cut 匹配剪辑          | 建立跨场景联系      | 形状、动作相似的画面 |
| Eye-line Match 视线匹配     | 引导观众看向目标     | 人物视线及目标画面  |
| POV Cut 主观视角            | 强化代入感        | 人物及第一人称画面  |
| Insert Cut 插入剪辑         | 突出重要细节       | 手部、设备、文字特写 |
| Cutaway 切离镜头            | 补充语境、隐藏瑕疵    | 环境及其他相关对象  |
| Cross-cutting 交叉剪辑      | 建立两条叙事线      | 两个并行发生的事件  |
| Parallel Montage 平行蒙太奇  | 表达对比和联系      | 不同空间的关联画面  |
| Jump Cut 跳切             | 压缩时间或制造不安    | 同场景不同时间状态  |
| Elliptical Editing 省略剪辑 | 跳过无关过程       | 事件前后状态     |
| J-cut                   | 下一场声音提前进入    | 下一场独立音轨    |
| L-cut                   | 上一场声音延续      | 上一场独立音轨    |
| Long Take 长镜头           | 沉浸感、真实感      | 连续稳定的长段表演  |
| Freeze / Hold 停留        | 强调信息、情绪或品牌   | 稳定关键帧及尾部素材 |

动作匹配、声音桥接、插入镜头等都是成熟的电影剪辑方法。

[image](https://www.google.com/s2/favicons?domain=https://www.adobe.com\&sz=32)

Adobe+2



这些 Skills 不应该只是文档，而应该包含适用条件、素材需求、生成任务模板、剪辑约束及典型组合。

## **2.4 自动维护电影拍摄的空间关系**

尤其是两个人对话，不能每一次都直接让 H3 自由发挥。

### **180° Rule · 轴线规则**

维持人物的屏幕左右位置和视线方向。必要时可通过连续移动机位、轴线上镜头或重新建立空间来实现有意越轴。

系统可以使用 Blender 或 Three.js 创建一个简单的 Virtual Set，只需要存储人物站位、朝向、物体位置、灯光方向和摄像机参数。

然后使用 FLUX、H3 Ref2V、LTX 控制工作流生成真实画面。

这样，所有生成任务就共享同一个空间约束，而不是仅仅共享文字 Prompt。

这里还有30度规则、运动方向连续性、视线连续性、道具状态连续性等。它们不必绝对执行，但应该作为导演有意识选择的约束。

[image](https://www.google.com/s2/favicons?domain=https://human.libretexts.org\&sz=32)

Humanities LibreTexts



对于你们的 ANet4D 仿真体系，这甚至可能形成一个有意思的结合：**利用4D场景及多机位资产作为生成式影视制作的空间控制层。**&#x20;

# **三、音乐驱动的视频制作：我认为这是最值得深挖的方向**

我查到一篇2026年5月的论文，与我们讨论的方向非常吻合：

[**BEAT: Rhythm-Elastic Alignment for Agentic Music-guided Movie Trailer Generation**](https://arxiv.org/abs/2605.27067?utm_source=chatgpt.com)

它指出，专业电影预告片的音乐与画面不是简单的一拍对应一个镜头，而是具有弹性关系：高能量音乐段落可以使用密集剪辑，低能量段落则允许镜头跨越多个小节。

论文提出了音乐视觉联合编码器 MuVA，以及能量自适应的动态规划算法 Bar-DP。

[image](https://www.google.com/s2/favicons?domain=https://arxiv.org\&sz=32)

arxiv.org



我认为我们可以把这个思路进一步扩展为 **Audio-Driven Cinematic Planning**，即以音频和情绪为核心的视频制作规划。

## **3.1 不是一条能量曲线，而是五条曲线**

### **Multi-dimensional Cinematic Energy**

90秒短片的多维制作曲线 · 概念演示

叙事情绪

音乐能量

镜头密度

视觉运动

信息密度

可切换查看不同曲线。它们应彼此配合，但并不要求时刻同步。

这五条曲线分别控制：

| 曲线                  | 对制作过程的影响        |
| ------------------- | --------------- |
| Narrative Emotion   | 剧情起伏、人物情绪、表演    |
| Music Energy        | 配器、节奏、音量、和声张力   |
| Cut Density         | 单位时间的镜头切换数量     |
| Visual Motion       | 人物运动、摄像机运动、画面速度 |
| Information Density | 观众需要接收的新信息量     |

例如，在情绪达到最高点时，反而可以让所有音乐突然消失，画面停留在人物的脸上。

这种**反向耦合**是高级导演能力之一，不是让所有曲线同时达到最高点。

## **3.2 让系统理解音乐结构，而不只是 BPM**

音乐至少需要分析以下几个层次。

| 层次               | 需要识别的内容        |
| ---------------- | -------------- |
| 音符及瞬态            | 鼓点、声音起始点、撞击声   |
| Beat             | 基本节拍           |
| Downbeat         | 小节第一拍          |
| Bar              | 小节结构           |
| Phrase           | 乐句及呼吸          |
| Section          | 前奏、主段、过渡、高潮、尾奏 |
| Harmonic Tension | 和声张力及解决        |
| Instrumentation  | 配器进入、退出和变化     |
| Silence          | 停顿、静默及情绪留白     |

我建议把这些信息全部转换成一个 **Music Map**，作为视频导演的输入。

可直接复用的离线组件：

| 项目                                                                                                           | 功能                 |
| ------------------------------------------------------------------------------------------------------------ | ------------------ |
| [All-In-One Music Structure Analyzer](https://github.com/openmirlab/all-in-one-infer?utm_source=chatgpt.com) | BPM、节拍、小节首拍、音乐段落识别 |
| [Beat This!](https://github.com/CPJKU/beat_this?utm_source=chatgpt.com)                                      | 高精度节拍及首拍定位         |
| [librosa](https://librosa.org/?utm_source=chatgpt.com)                                                       | 音频能量、瞬态、频谱、和声等分析   |
| [Demucs](https://github.com/facebookresearch/demucs?utm_source=chatgpt.com)                                  | 音乐分轨               |
| [ACE-Step 1.5](https://ace-step.github.io/ace-step-v1.5.github.io/?utm_source=chatgpt.com)                   | 本地音乐生成             |
| [HunyuanVideo-Foley](https://github.com/Tencent-Hunyuan/HunyuanVideo-Foley?utm_source=chatgpt.com)           | 根据视频生成同步音效         |

这些组件可以组成真正的离线音乐生成与理解系统。All-In-One 已经可以直接将音乐分析为节拍、首拍和功能段落；Beat This 则能够提供进一步的节拍定位。

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+3



## **3.3 音乐不是决定所有剪辑点，而是提供一套时间结构**

### **Music-guided Editing**

机械卡点弹性剪辑长镜头

镜头数量

# **13**

平均镜头时长

# **1.85s**

低能量段落保持较长镜头，高潮处集中切换，随后重新放缓。

甚至可以进一步让**镜头内部的动作**与音乐对齐，而不是只让剪辑点与鼓点对齐。

例如，音乐高潮出现时，不一定需要切换镜头。也可以让产品恰好完全展开、人物恰好转过头、镜头恰好到达最高点、灯光恰好亮起。

2025年的研究 [Let Your Video Listen to Your Music!](https://arxiv.org/abs/2506.18881?utm_source=chatgpt.com) 已经探索了运动关键帧与音乐节拍对齐，然后进行节奏感知的视频补全。

[image](https://www.google.com/s2/favicons?domain=https://arxiv.org\&sz=32)

arxiv.org



这对于 H3 的 FL2V、Ref2V 以及首尾帧控制非常有启发。

## **3.4 应该有三种音乐导演模式**

| 模式           | 工作方式            | 适用内容         |
| ------------ | --------------- | ------------ |
| Music First  | 先生成音乐，再根据音乐组织分镜 | MV、广告、品牌发布片  |
| Story First  | 先建立对白与剧情，再设计音乐  | 电影、短剧、纪录片    |
| Co-evolution | 音乐和画面反复调整，交替优化  | 高质量电影预告、艺术短片 |

我最建议以第三种模式作为高级功能。

先用临时音乐形成 Animatic（动态故事板），再拍摄素材、生成初剪，随后重新作曲，再根据音乐修正剪辑，甚至针对某一乐句补拍新的镜头。

整个流程可以反复进行，而不只是一次性生成。

# **四、端到端的动态导演系统**

我建议将这套系统定义成一个 **Stateful Autonomous Production System**，而不是固定的 ComfyUI 工作流。

### **Creative Director**

用户意图、剧情、审美、世界观

**Story Designer**

剧本、人物、情绪曲线

**Music Director**

音乐、节拍、声音结构

**Previsualization Studio**

资产生成 · 虚拟场景 · 故事板 · Animatic

## **Production Policy**

持续训练的核心小模型

下一步任务

底模选择

LoRA 组合

权重选择

补拍策略

工作流选择

**Dynamic GPU Runtime**

FLUX / MOSS

H3 / LTX

LLM / VLM

Audio

Blender

Refine / VFX

**Rushes & Dailies**

多机位素材 · 候选版本 · VLM 时间轴标注

**Autonomous Editing Room**

Assembly → Rough Cut → Fine Cut → Picture Lock

发现叙事或素材缺口，返回导演重新制作

**Finishing Studio**

配乐、拟音、调色、精修、合成、超分

**Final Master**

成片 + 工程 + 生产轨迹 + 训练样本

## **4.1 最有意思的部分：允许剪辑师要求导演补拍**

传统 AI 视频系统：

`分镜 → 生成 → 剪辑`

我们的系统：

`分镜 → 生成 → 初剪 → 发现问题 → 重新分镜 → 补拍 → 再剪辑`

例如：

| 剪辑师发现的问题    | 返回制作系统的任务        |
| ----------- | ---------------- |
| 情绪转变太突然     | 补拍2秒人物反应镜头       |
| 两个镜头衔接生硬    | 补拍一个动作匹配镜头       |
| 对话缺少真实感     | 增加听者反应和停顿        |
| 产品展示太平淡     | 补拍微距及不同焦段的镜头     |
| 音乐高潮没有对应内容  | 创建一个新的 Hero Shot |
| 观众不知道人物在看什么 | 增加 POV 或过肩镜头     |
| 场景转换过于突然    | 增加环境建立镜头或声音桥     |
| 原本的分镜节奏太慢   | 拆分事件，重新设计机位      |

真正聪明的导演台应该能够发现：**当前缺少的不是更好的采样参数，而是一种尚未拍摄的镜头。**

## **4.2 不断优化，但不推倒重来**

系统应具备类似 Git 的非破坏式版本管理。

```plaintext
Project
├── Story Bible
├── Visual Bible
├── Music Map
├── Scene 001
│   ├── Event 001
│   │   ├── Camera A
│   │   │   ├── Take 001
│   │   │   └── Take 002
│   │   ├── Camera B
│   │   └── Insert Shots
│   └── Event 002
├── Edit v001 - Assembly
├── Edit v002 - Rough Cut
├── Edit v003 - Fine Cut
├── Edit v004 - Picture Lock
└── Final Master
```

所有素材不可变，时间轴可以反复修改；重新生成某个镜头，也不能直接覆盖原始素材。

建议使用 [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO?utm_source=chatgpt.com) 表达轨道、片段、剪辑点和转场，再由 FFmpeg、Blender、Remotion 等渲染执行。OTIO 本身是时间轴描述与交换格式，并不是视频渲染引擎。

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



最终输出除了 MP4，还应包含：

- 可重新编辑的时间轴；
- 全部原始素材和资产；
- 模型、LoRA、Seed、工作流及参数；
- 每一次导演决策及修改记录；
- 独立音乐、对白、音效和环境声轨道。

这才是一个可以不断演化的电影工程。

# **五、8卡 RTX PRO 6000：设计真正的动态负载执行引擎**

假设你们使用的是 RTX PRO 6000 Blackwell 96GB，那么8卡总物理显存为768GB。需要注意，这并不是一块统一的768GB显存，模型跨卡运行仍然依赖软件并行策略和 PCIe 拓扑。

[image](https://www.google.com/s2/favicons?domain=https://www.nvidia.com\&sz=32)

NVIDIA+1



我不建议永久将某几张卡分配给固定模型，而是建立 **Elastic Model Runtime**。

## **5.1 GPU 的动态工作状态**

### **8× RTX PRO 6000 · Dynamic Runtime**

视频拍摄

GPU 0

H3 A

96 GB

GPU 1

H3 A

96 GB

GPU 2

H3 B

96 GB

GPU 3

H3 B

96 GB

GPU 4

H3 C

96 GB

GPU 5

H3 C

96 GB

GPU 6

LTX

96 GB

GPU 7

LTX

96 GB

按制作阶段动态调整的资源分配示意，不代表模型实际所需卡数或并行配置。

一个项目运行过程中，GPU 可以反复执行：

`加载 LLM → 规划任务 → 卸载 LLM → 加载 H3 → 批量拍摄 → 卸载 H3 → 加载 VLM → 分析素材 → 再加载 H3`

如果显存充足，也可以保持一些常用模型驻留，以避免不必要的加载等待。模型切换本身不是目标，充分利用计算资源进行更多有效的创作才是目标。

## **5.2 建议的工程组件**

| 组件                | 建议实现                              |
| ----------------- | --------------------------------- |
| GPU Supervisor    | NVML + Python Worker Supervisor   |
| 任务队列              | PostgreSQL + 本地任务调度器              |
| LLM / VLM Runtime | kLLM、vLLM 或 SGLang                |
| Diffusion Runtime | ComfyUI + kLLM 自定义 Backend        |
| Workflow Compiler | Python + JSON Schema              |
| Model Registry    | SQLite / PostgreSQL + Safetensors |
| 权重缓存              | NVMe + CPU RAM + GPU Cache        |
| 进程管理              | 独立 Worker、进程隔离及回收                 |
| 项目状态              | Event Sourcing                    |
| 媒体资产              | 本地 CAS 内容寻址存储                     |
| 3D及确定性渲染          | Headless Blender / Three.js       |
| 非线性剪辑             | OpenTimelineIO + FFmpeg           |

ComfyUI 已有 `/prompt`、`/ws`、`/free` 等接口，可以程序化提交任务、监听状态和释放模型占用。Qwen3-VL 也支持本地视频推理。

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub+1



所以第一代完全可以在 Headless Linux 环境运行，不需要真正打开 ComfyUI 的网页。

关键是让导演台调用的是标准化的任务接口，而不是固定的工作流文件。

## **5.3 关于纯离线**

我建议设计两种运行模式：

| 模式              | 配置                           |
| --------------- | ---------------------------- |
| Air-gapped      | 全部模型、素材、生成、分析及剪辑都在本地         |
| External Review | 完成本地制作后，可选择提交成片或关键帧给外部高级模型审查 |

Seed Audio 1.5 官方确实支持视频条件生成、对白、音乐、拟音、分轨及最长6分钟生成，但目前我能确认的是其产品及 API 能力，没有确认公开可下载的完整本地权重。

[image](https://www.google.com/s2/favicons?domain=https://seed.bytedance.com\&sz=32)

seed.bytedance.com+1



因此离线版可以先使用 ACE-Step 1.5 + HunyuanVideo-Foley + 本地 TTS + H3 原生音频，未来再接入更强的音频模型。

同样，GPT-6.3-Astra 或 Claude Code 如果调用外部服务，就不属于严格离线模式。可以把它们设计为可选的最终审片接口，不需要绑定到核心流程。目前我也没有核实你所指 GPT-6.3-Astra 的具体可调用接口。

# **六、重新设计我们要训练的小模型**

之前的 GenRouter 只关注模型选择，现在我认为需要扩大它的任务定义。

建议命名为：

**Cinema Policy Network（CPN）**

或者科研上称为：

**Generative Production Policy Model**

它负责学习整个制作过程中的决策，而不是学习如何生成图片和视频。

## **6.1 它需要理解当前制作状态**

假设现在有一个90秒的电影项目。

调度模型应当知道：

| 状态              | 输入信息           |
| --------------- | -------------- |
| Creative Intent | 用户的创作意图        |
| Story State     | 剧情进展、人物关系      |
| Music State     | 音乐段落、能量、节拍     |
| Asset State     | 已有角色、产品和场景     |
| Shot State      | 当前机位、景别、动作     |
| Footage State   | 已生成的候选素材       |
| Edit State      | 当前剪辑版本及其缺口     |
| Model State     | 底模与 LoRA 的能力画像 |
| Runtime State   | GPU、模型驻留及任务状态  |
| History State   | 已尝试的生成方案和修改记录  |

它的输出也不只是一个模型名称，而是一个动作。

## **6.2 建立标准化的 Production Action Space**

| 动作                | 具体行为          |
| ----------------- | ------------- |
| `PLAN_SCENE`      | 重新规划场景及叙事     |
| `CREATE_ASSET`    | 生成新的图片、人物、道具  |
| `CREATE_CAMERA`   | 创建新的拍摄角度      |
| `GENERATE_TAKE`   | 使用特定模型生成候选素材  |
| `COMPOSE_LORA`    | 选择多个 LoRA 及权重 |
| `CHANGE_MODEL`    | 更换基础生成模型      |
| `CHANGE_WORKFLOW` | 更换生成流程        |
| `EXTEND_SHOT`     | 延长现有镜头        |
| `REFINE_SHOT`     | 对已有镜头进行精修     |
| `RESHOOT`         | 重新拍摄已有镜头      |
| `INSERT_SHOT`     | 添加新的叙事镜头      |
| `RECUT`           | 修改剪辑点与素材顺序    |
| `RECOMPOSE_MUSIC` | 重新生成或修改音乐     |
| `RETIME`          | 调整动作与音乐节奏     |
| `LOCK_SEQUENCE`   | 锁定已完成的段落      |
| `FINALIZE`        | 完成最终制作        |

例如：

```json
{
  "action": "INSERT_SHOT",
  "scene": "scene_04",
  "purpose": "emotional_reaction",
  "shot": {
    "scale": "close_up",
    "duration": 2.8,
    "camera": "reverse_angle",
    "motion": "static"
  },
  "model": "h3-ref2va",
  "loras": [
    {"id": "human_realism", "weight": 0.65},
    {"id": "natural_expression", "weight": 0.8}
  ],
  "candidate_count": 4,
  "references": ["character_a", "scene_04_master"]
}
```

这是动作接口的设计示例，其中的 LoRA 和权重并不是实测的最优值。

## **6.3 小模型架构**

Creative Encoder

用户意图与叙事

Visual Encoder

人物、场景及已有素材

Audio Encoder

音乐结构与情绪

Model Encoder

模型、LoRA、历史行为

Timeline Encoder

当前剪辑与镜头状态

History Encoder

历史决策及制作轨迹

### **Production State Tokens**

**Production Policy Transformer**

建议初期10M–50M参数，不含冻结编码器

Action Head

下一步制作行为

Model Head

生成模型选择

Adapter Head

LoRA 动态检索

Weight Head

连续权重预测

Workflow Head

生成及精修策略

Shot Head

机位、景别和时长

**Executable Production Action**

我建议第一代不要直接做一个统一的、端到端预测所有动作的模型，而是共享 State Encoder，再逐步训练三个决策头。

| 子策略               | 学习内容                |
| ----------------- | ------------------- |
| Generation Policy | 选底模、选 LoRA、配权重、选工作流 |
| Coverage Policy   | 选择拍摄角度、景别、补拍内容      |
| Editorial Policy  | 决定素材使用、切换点、音画关系     |

最终可以统一到同一个 Policy Transformer 中。

# **七、怎么让它不断增量训练？**

我觉得这件事最大的优势是：**我们不需要提前完成整个小模型的训练，才能启动自动导演台。**

应该反过来做。

## **7.1 第一代导演台由 LLM 驱动**

先使用强大的 LLM，配合电影制作 Skills、Model Registry 和工作流模板，做出完整的自动制作系统。

然后让它每次执行都产生一份结构化的决策记录。

**Teacher LLM + Cinematic Skills**

最初的制作决策来自大模型

**实际执行完整的电影制作**

**Production Trajectory Dataset**

状态 · 动作 · 结果 · 下一状态

**Student Production Policy**

行为克隆 · 多任务学习 · 增量训练

**逐步接管制作决策**

不确定的任务仍然由 Teacher 处理

持续生产新的决策轨迹

这是一种类似 Teacher-Student Distillation + Behavior Cloning + DAgger 的开发路线：初期由 Teacher 示范，后期 Student 参与决策，Teacher 处理它不擅长的状态并提供纠正示范。

它不要求我们一开始就建立复杂的 Reward Model。

但是需要保存大模型为什么修改、最终选择了哪个版本、哪些候选被放弃，以及修改前后的真实结果。否则无法区分好的制作决策与坏的制作决策。

## **7.2 数据集不是视频库，而是电影制作轨迹库**

每一个项目最终可能产生：

| 数据类型      | 示例规模     |
| --------- | -------- |
| 场景设计      | 10       |
| 叙事事件      | 30       |
| 分镜设计      | 60       |
| 图片资产生成    | 200      |
| 视频生成候选    | 300      |
| LoRA 配置记录 | 300      |
| 剪辑操作      | 200      |
| 补拍及修复动作   | 100      |
| 音频生成及修改   | 50       |
| 导演决策轨迹    | 1,000条以上 |

以上是一个较复杂项目的数据规模假设，而不是已经取得的数据。

制作100部不同题材的短片，就有可能积累十万级真实制作决策。

其中最有价值的数据实际上是：

`当前制作状态 → 尝试的行为 → 实际生成素材 → 最终采用的行为`

特别是那些需要多次修改、替换模型、补拍才能完成的案例。

## **7.3 增量训练策略**

| 阶段 | 训练方式                          | 模型学习的能力              |
| -- | ----------------------------- | -------------------- |
| V0 | 无训练，LLM + Skills              | 实现完整导演流程             |
| V1 | Behavior Cloning              | 模仿成功的制作决策            |
| V2 | 多任务监督学习                       | LoRA 选择、权重、工作流       |
| V3 | Preference Learning           | 学习最终采用的方案与被放弃方案的区别   |
| V4 | Action-conditioned Prediction | 预测制作行为带来的结果          |
| V5 | Continual Policy Learning     | 持续吸收新模型、新 LoRA、新制作经验 |

每次积累一批新的决策轨迹，就可以使用历史样本回放、新任务微调和旧版本蒸馏来更新模型。

同时保留一套固定的回归测试项目，避免增量训练造成灾难性遗忘。

新模型不应训练完成后直接接管导演台，而应该先与旧版本并行生成决策，在验证通过后再切换。

# **八、JEPA 方向还值不值得做？**

值得，但它应该属于后续科研方向，而不是整个系统的前置条件。

我现在更倾向于将 JEPA 用于预测 **Production State Transition（制作状态转移）**，而不仅仅是预测一个视频 Embedding。

**State Sₜ**

当前故事、素材、时间轴

**Action Aₜ**

补拍、切换模型、重新剪辑

**Production World Model**

预测执行某个制作动作后的状态变化

补拍特写

预测新状态

调整音乐

预测新状态

重新生成

预测新状态

**Production Planning**

规划多个步骤后的作品状态

例如当前镜头情绪不足，可以有三条制作路径：

- 重新训练或者更换表演 LoRA；
- 增加反应镜头并重新剪辑；
- 保持画面不变，重做音乐与声音。

小模型未来应该能够理解这些制作行为可能产生的不同作用。

Meta 的 V-JEPA 2-AC 已经证明动作条件潜空间预测可以服务于规划，虽然其研究对象是物理世界中的机器人操作，并非影视制作。

[image](https://www.google.com/s2/favicons?domain=https://ai.meta.com\&sz=32)

Research - AI at Meta



我们可以将这个思路迁移到一个新的领域：**生成式媒体制作空间中的动作预测与规划。**

但是否真的需要 JEPA，需要与普通的行为克隆、多任务 Transformer 进行对照实验，不能仅仅因为它是热门架构就强行引入。

# **九、值得深入研究和复用的论文**

我筛选出下面这些，比普通的文生视频论文更贴近我们的目标。

| 论文 / 项目                                                                                        | 年份   | 值得学习的内容             |
| ---------------------------------------------------------------------------------------------- | ---- | ------------------- |
| [FilmGPT](https://arxiv.org/abs/2607.14645?utm_source=chatgpt.com)                             | 2026 | 从电影中学习镜头序列规律        |
| [BEAT](https://arxiv.org/abs/2605.27067?utm_source=chatgpt.com)                                | 2026 | 音乐能量驱动的弹性剪辑         |
| [Let Your Video Listen to Your Music](https://arxiv.org/abs/2506.18881?utm_source=chatgpt.com) | 2025 | 视频运动关键帧与音乐节拍对齐      |
| [EditIQ](https://arxiv.org/abs/2502.02172?utm_source=chatgpt.com)                              | 2025 | LLM 对白理解、视觉显著性与镜头选择 |
| [V-JEPA 2](https://ai.meta.com/research/vjepa?utm_source=chatgpt.com)                          | 2025 | 动作条件预测及规划           |
| [Roughcut](https://graphics.stanford.edu/papers/roughcut/?utm_source=chatgpt.com)              | 2017 | 根据对话和剪辑语法选择多机位素材    |
| [MovieShots](https://movienet.github.io/projects/eccv20shot.html?utm_source=chatgpt.com)       | 2020 | 景别及运镜自动识别           |
| [MovieNet](https://movienet.github.io/?utm_source=chatgpt.com)                                 | 2020 | 电影场景、人物、动作及镜头结构数据   |

尤其是 FilmGPT、BEAT、Roughcut 这三个项目。

FilmGPT 通过学习电影镜头之间的序列规律，从已有素材中预测下一镜头；Roughcut 将对白与多机位素材对齐，再按照电影剪辑语法组织素材；BEAT 则研究音乐与镜头长度之间的弹性对应关系。

[image](https://www.google.com/s2/favicons?domain=https://arxiv.org\&sz=32)

arxiv.org+2



它们分别对应了我们系统的三个关键能力：

**镜头序列预测、虚拟多机位拍摄、音乐驱动剪辑。**

MovieNet 和 MovieShots 也可以作为小模型的预训练参考数据，其中 MovieShots 包含约4.6万个带景别和运动类型标注的镜头。但原始电影素材的获取、使用和训练授权需要单独确认。

[image](https://www.google.com/s2/favicons?domain=https://movienet.github.io\&sz=32)

movienet.github.io+1



# **十、我建议最终形成的项目结构**

```plaintext
cinema/
│
├── director/             # LLM 自主导演
├── skills/
│   ├── cinematography/   # 摄影及镜头语法
│   ├── editing/          # 剪辑语法
│   ├── storytelling/     # 叙事方法
│   ├── sound_design/     # 声音设计
│   ├── music/            # 音乐导演
│   └── workflows/        # 生成经验
│
├── previsualization/     # 动态故事板及虚拟机位
├── assets/               # 人物、场景、产品资产
├── registry/             # 模型及 LoRA 能力画像
├── runtime/              # 8卡动态模型执行
├── workflows/
│   ├── image/
│   ├── video/
│   ├── audio/
│   └── finishing/
│
├── editor/               # 自主非线性剪辑
├── timeline/             # Story / Production / Edit
├── musicmap/             # 音乐结构与能量曲线
├── continuity/           # 空间及主体一致性
│
├── experience/           # 完整制作轨迹数据库
├── policy/
│   ├── encoders/
│   ├── generation/
│   ├── coverage/
│   ├── editorial/
│   ├── training/
│   └── continual/
│
└── projects/             # 可持续修改的电影工程
```

其中我最希望沉淀的，并不是几十套写死的 ComfyUI JSON，而是以下四类资产。

| 核心资产                  | 长期价值               |
| --------------------- | ------------------ |
| Cinematic Skills      | 将专业电影制作知识转化为程序化决策  |
| Workflow Registry     | 不断积累经过验证的模型组合及工作流  |
| Production Experience | 记录实际生成、修改、补拍、剪辑全过程 |
| Production Policy     | 从真实制作经验中持续学习的小模型   |

# **十一、第一代系统应该做到什么程度？**

建议暂时不做复杂的评价体系、不训练 JEPA、不开发大型前端，而是集中力量把以下过程完全自动化。

### **Autonomous Cinema V1**

0/12

本地动态加载和卸载 LLM、VLM、H3、FLUX 等模型

建立模型及 LoRA 注册库和工作流能力描述

自动生成剧本、人物资产、场景及视觉风格指南

生成音乐并提取节拍、段落及能量曲线

建立动态故事板和虚拟多机位拍摄计划

同一叙事事件自动生成多个机位、多条 Take

VLM 自动标注可用时间段、动作及异常

LLM 根据电影语法实施非线性剪辑

根据音乐节奏重新调整剪辑点

自动识别素材缺口、重新分镜及补拍

自动完成调色、精修、音效和混音

保存全部制作轨迹，支持小模型增量训练

&#x20;复制研发清单

第一版建议用60～90秒电影级短片作为验收任务，而不是追求几分钟的视频时长。

让8张 GPU 反复生成素材，允许生成10分钟甚至更长的候选素材，再剪辑成最终90秒的作品。保留每一次制作决策，允许局部推翻剧本、调整音乐、修改分镜、补拍并重新剪辑。

虽然不需要优化推理成本，但仍应有可配置的制作轮数、质量审核及终止机制，防止 Agent 陷入无限重生成。

# **十二、最终的科研愿景**

我觉得这个项目甚至可以脱离传统的 AIGC 平台概念，称为：

**CinemaOS — A Self-Improving Generative Production System**

一个能够持续学习电影制作知识、持续接入新生成模型、持续积累创作经验的生成式影视操作系统。

它不是一个更大的视频模型，而是一个能够指挥大量视频模型工作的系统。

它不需要将所有知识都训练进一个 H3 或 FLUX，而是学习如何组织、调用和组合这些模型。

随着不断制作新的影片，它逐渐学会：

- 什么样的内容应该使用什么模型；
- 什么样的 Prompt 应该组合哪些 LoRA；
- 不同镜头应该如何拍摄；
- 哪些画面值得保留；
- 何时应该补拍；
- 如何用音乐控制叙事；
- 如何通过反复制作获得更好的最终作品。

**自动化工作流是它的身体，制作经验数据库是它的记忆，持续增量训练的 Production Policy 是它逐渐形成的导演能力。**

我最建议先把这个闭环跑起来。上述架构目前属于研究和工程设计方案，尚未在你们的8卡机器上进行实际部署测试；尤其是跨模型画面一致性、多机位表演对齐和动态 LoRA 兼容性，是第一阶段最值得攻克的三个技术难点。
