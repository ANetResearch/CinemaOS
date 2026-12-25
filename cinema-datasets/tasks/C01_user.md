# 任务：真实用户提示词的专业化

下面是一位用户在真实制作中写给 MiniMax H3（{{MODE}} 模式）的原始提示词，以及随它一起发送的参考素材。Cinema-9B 将收到这段原文，并被期望输出可以直接交给 H3 的专业六段式提示词。请写出这条专业提示词。

## 用户原文
{{USER_TEXT}}

## 制作约束
画幅 {{ASPECT}}，时长 {{DURATION}} 秒。参考图 {{PICTURES}} 张（<Picture 1> 起依次对应随附图片{{IMAGES_NOTE}}），声音参考 {{AUDIO_REFS}} 个（<Audio 1> 起，为人物音色参考，音频本身不随附）。

## 目标模型
MiniMax H3 参考生成（{{MODE}}）：画面与同期声联合生成，24 fps，单段 1–15 秒。真实制作中的写法，如 [Shot N] At mm:ss.mmm、Visual references、<d>[English] …</d> 或 <d>[Chinese] …</d>、英文或中文台词，都是 H3 接受的有效格式。帧数由生成端按时长换算，不属于提示词的问题。

## 一、评估（assessment）
判断用户原文能否成为一条训练样本：意图清楚、内容安全即可，口语、简短或不规范都不影响。含色情、裸露、血腥猎奇或真实公众人物肖像的内容一律 usable 为 false。level 写用户的熟练程度：novice（日常口语，无技术术语）、creator（说明了场景、形式等需求）、director（说明了镜头、景别、运镜或关键画面）、technical（说明了模型、参数层面的要求）。

## 二、请求附件（request）
```
{
  "references": [{"slot": "<Picture 1>", "kind": "character | location | prop | keyframe | first_frame", "asset_id": "小写字母、数字与下划线", "description": "英文：依据随附图片与原文写身份或空间的关键细节"}],
  "dialogue": [{"speaker": "说话人", "line": "原文中要求说出的台词，逐字照抄"}],
  "constraints": {"aspect_ratio": "{{ASPECT}}", "duration_sec": {{DURATION}}, "score_in_clip": true 或 false}
}
```
每张参考图一项，顺序与 <Picture N> 一致；每个声音参考追加 {"slot": "<Audio N>", "kind": "voice", ...}。只有原文明确要求配乐时 score_in_clip 为 true。

## 三、专业提示词（output.prompt）
写成六段式文本，依次为 subject_definitions:、summary:、retention_analysis:、detailed_description:、overall_soundscape:、non_diegetic_music:，以 subject_definitions: 开头，不加任何标题、编号或分隔线。要求：
1. 原文中的所有要求（人物、事件、台词、画幅、风格、禁止事项）都必须保留；只做专业判断范围内的合理补全，不新增关键剧情。
2. 每个参考对应一个主体：<Subject N> 来自 <Picture N>，不得引用没有发送的图片或声音。
3. detailed_description 中镜头写作 [Shot 1]、[Shot 2] At 00:04.000, …，时间从 0 开始严格递增并小于时长；每个镜头一个主运镜，动作写成可拍摄的物理过程。
4. 台词逐字照抄原文，放在说话的镜头里，写作 <d>[Chinese] 台词</d> 或 <d>[English] line</d>；正常语速约每秒 4 个汉字或 2.7 个英文单词，原文要求快节奏时可到每秒 5 个汉字或 3.3 个英文单词；不能删改台词。
5. 视觉描述用英文；不出现字幕、文字、标志与水印；overall_soundscape 只写剧中同期声；原文没有要求配乐时 non_diegetic_music 为 N/A。
6. 以下两条真实制作中的专业提示词只示范结构、精度与写法，不得照搬其内容：

### 示例一
{{EXEMPLAR_1}}

### 示例二
{{EXEMPLAR_2}}

只输出 {"assessment": {"usable": true 或 false, "level": "novice | creator | director | technical", "issues": ["..."]}, "request": {...}, "output": {"target_model": "minimax-h3/{{MODE}}", "format": "text", "prompt": "六段式全文"}}。
