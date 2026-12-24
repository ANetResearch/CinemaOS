# 项目发起人的补充要求（2026-12-24）

本文记录项目发起人在设计原文之外补充的目标与约束，作为设计与验收的依据。设计原文见 `cinemaos-proposal.md`。

## 一、最初的目标

结合 ComfyUI 导演台节点（[ComfyUI_MiniMaxH3_Director](https://github.com/AIMixer/ComfyUI_MiniMaxH3_Director)），设计一套端到端、动态的制作系统：

- 根据用户的 Prompt，选择合适的 LoRA，自行选配权重与流程，一环一环地优化视频输出；
- 参照 Higgsfield AI 大师课（[academy/courses](https://higgsfield.ai/zh/academy/courses)）的制作流程，逐个切片进行生成；
- 由 VLM 标记剪辑点，由 LLM 判断并实施剪辑；
- 配以连贯的音乐与音效（曾提及 Seed Audio 1.5），最终形成成片。

## 二、最有价值的部分

一个能够根据 Prompt 解析出合适的模型组合、LoRA 组合及对应权重的小模型，并且可以不断增量训练。发起人希望了解如何构建这样的小模型，以及是否可以采用类似 JEPA 的思路。

## 三、资源与质量取向

- 目标不是节省推理成本，而是不计成本地提高质量。
- 在 8 卡 RTX PRO 6000 上以纯离线方式运行，通过不断的负载切换与模型更换（LLM、VLM、H3、FLUX 等），尽量生成质量更好的视频或图片。

## 四、评价

- 最终评价可以从简：接入外部高级模型（例如 GPT-6.3-astra）或 Claude Code 进行审片即可。
- 现阶段先不处理评价体系，优先建成动态的全自动导演台。

## 五、剪辑与音频

- 能量曲线的思路予以肯定；以音频指导视频剪辑。
- 需要深入研究剪辑这门学问，在反复分镜、切换角度等做法的基础上挖掘得更深。

## 六、最终沉淀

- 一套自动化制作流程；
- 一个可以不断增量训练、聪明的调度小模型（2026-12-24 起即 Cinema-9B，见第八节）。

## 七、范围

- 推理服务不在本项目范围内：推理引擎由其他团队迭代，CinemaOS 负责编排与调用现有推理服务。
- 凡是涉及模型调用与推理的需求，都由 kLLM 提供的接口完成，包括动态切换与挂载模型；CinemaOS 只做编排。
- 当前阶段先完成 CinemaOS 的整体设计。

## 八、Cinema-9B（2026-12-24）

- CinemaOS 中可以反复迭代的模型采用 Cinema-9B 的设计思路，设计原文见 `cinema-9b.md`，须完整记录并严格遵循。
- 基础模型为 Qwen3.5-9B BF16；外部 GPT、DeepSeek、Claude 担任总导演，Cinema-9B 担任专项导演团队，即摄影指导、技术导演、分镜师、剪辑顾问与生成模型专家。
- Cinema-9B 必须能够很好地调配当前市面上的整个模型生态：Civitai、ai-toolkit 等处涉及的各类基础模型（如 Z-Image、FLUX、Krea 2、Qwen-Image、MiniMax H3）与各类 LoRA，并能为这些模型与方式产出可执行的脚本与产物。ai-toolkit 是了解生态的参照，并非学习对象。
- 项目发起人训练时使用 ai-toolkit（[ostris/ai-toolkit](https://github.com/ostris/ai-toolkit)）。
