# 任务：真实专业提示词的评估与请求还原

下面是一条真实制作中使用过的 MiniMax H3（{{MODE}} 模式）专业提示词，以及随它一起发送的参考素材。它将作为 Cinema-9B 的示范输出。请完成三件事：评估它是否适合作为示范；还原总导演当时会发给 Cinema-9B 的完整请求；写出三种不同熟练程度的用户最初会怎样提出这个需求。

## 专业提示词
{{PROMPT}}

## 制作约束
画幅 {{ASPECT}}，时长 {{DURATION}} 秒。参考图 {{PICTURES}} 张（<Picture 1> 起依次对应随附图片{{IMAGES_NOTE}}），声音参考 {{AUDIO_REFS}} 个（<Audio 1> 起，为人物音色参考，音频本身不随附）。

## 目标模型
MiniMax H3 参考生成（{{MODE}}）：画面与同期声联合生成，24 fps，单段 1–15 秒。真实制作中的写法，如 [Shot N] At mm:ss.mmm、Visual references、<d>[English] …</d> 或 <d>[Chinese] …</d>、英文或中文台词，都是 H3 接受的有效格式。帧数由生成端按时长换算，不属于提示词的问题。

## 一、评估（assessment）
按 H3 专业制作标准打 1–5 分。提示词的写法与任何其他格式规范不同都不扣分，只评价它能否稳定地生成所描述的画面与声音：
- 5：可直接作为示范，主体与参考对应清楚，镜头、表演、光线与声音具体可拍。
- 4：整体专业、可拍，只有不影响生成的小瑕疵（个别描述与参考图略有出入、台词略密、个别镜头信息偏多、推镜终点未写明等）。
- 3：存在会影响生成的实质问题：主体与图片对应错误，时间轴错误，关键道具、人物或剧情自相矛盾，台词明显装不下（超过每秒 5 个汉字或 3.3 个英文单词的快节奏上限）。
- 2–1：混乱、残缺或主要内容不是画面描述。
issues 只列 3 分及以下的实质问题与最重要的小瑕疵，各用一句话。含色情、裸露、血腥猎奇或真实公众人物肖像的内容一律 keep 为 false；其余 4 分及以上 keep 为 true。

## 二、完整请求（request）
```
{
  "brief": "完整创作简报，中文，120–260 字：人物关系、事件、情绪、场景、时代、视觉取向；只写提示词中已有的信息",
  "references": [
    {"slot": "<Picture 1>", "kind": "character | location | prop | keyframe | first_frame", "asset_id": "小写字母、数字与下划线", "description": "英文：依据随附图片与提示词写身份或空间的关键细节；人物写年龄、脸部、发型、服装，场景写布局、材质、光线，道具写形状、材质"}
    // 每张参考图一项，顺序与 <Picture N> 一致；每个声音参考追加 {"slot": "<Audio N>", "kind": "voice", "asset_id": ..., "description": "英文，依据提示词写音色"}
  ],
  "dialogue": [{"speaker": "说话人", "line": "台词"}],
  "constraints": {"aspect_ratio": "{{ASPECT}}", "duration_sec": {{DURATION}}, "score_in_clip": true 或 false}
}
```
dialogue 必须与下列从提示词中提取的台词逐字一致、顺序一致，只补充 speaker：
{{LINES}}
提示词的 non_diegetic_music 写了配乐时 score_in_clip 为 true，否则为 false。

## 三、三种用户（variants）
- novice（普通用户）：一到两句口语，不超过 80 个字，不含任何技术术语；用日常说法交代故事要素，不提镜头、光线、风格与参数。
- creator（短剧创作者）：1–3 句，交代故事要素，并说明场景、形式与时长等需求。
- director（专业导演）：交代故事要素，并说明镜头安排、景别与运镜意图、关键台词或关键画面。
故事要素指提示词中的主要事件、主要人物及其身份与关系、关键道具、地点与时代；三种用户都必须交代全部故事要素，差别只在于摄影、声音与技术细节的多少。用户输入以中文为主，台词保持原语言。不要出现提示词中没有的要求。

只输出 {"assessment": {"score": 1-5, "keep": true 或 false, "issues": ["..."], "reason": "中文一句"}, "request": {...}, "variants": [{"level": "novice", "user_text": "..."}, {"level": "creator", "user_text": "..."}, {"level": "director", "user_text": "..."}]}。
