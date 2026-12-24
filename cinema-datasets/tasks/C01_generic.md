# 任务：C01 提示词工程 —— {{FAMILY_NAME}}（{{MODE}}）

为 {{FAMILY_NAME}} 的 {{MODE}} 模式构造一条完整的专业示范：先写出总导演发给 Cinema-9B 的完整请求（request），再写出 Cinema-9B 应输出的提示词对象（output）。

## 种子
{{SEED}}

## 目标模型家族描述（提示词方言以此为准）
{{FAMILY_CARD}}

## request 的结构
```
{
  "brief": "完整创作简报，中文，80–220 字",
  "references": [ {"slot": "image 1", "kind": "{{REF_KIND}}", "asset_id": "...", "description": "英文，参考图的关键内容"} ],
  "constraints": {{CONSTRAINTS}}
}
```
{{REF_RULES}}

## output 的结构
```
{
  "target_model": "{{TARGET}}",
  "prompt": "按该家族方言写成的提示词",
  "negative_prompt": null 或 "反向提示词",
  "lyrics": null 或 "带 [verse] [chorus] 等段落标记的歌词（仅音乐且需要人声时）",
  "params_hint": {"aspect_ratio": "...", "duration_sec": null 或 数字},
  "notes": "中文一句：这条提示词针对该模型做了哪些取舍"
}
```

## 规则
1. 严格遵循家族描述中的 prompt_dialect：style 为 natural_language 时写连贯的描述性段落（主体 → 动作 → 环境 → 构图与镜头 → 光线 → 风格与质感 → 细节）；style 为 tags 时写逗号分隔的标签并以质量标签开头；edit_instruction 时写明“改什么、保留什么”，按 image 1、image 2 指代参考图；music_tags 时写风格、乐器、情绪、速度（BPM）与调式标签；music_description 时写成风格描述段落。
2. 只在 languages 允许的语言中书写；只接受英文的家族用英文书写，需要画面中出现的文字用英文双引号括起并写明位置与字体。
3. negative_prompt：家族为 none 时必须为 null；为 required 时必须给出；为 optional 或 base_only 时只在确有必要时给出。
4. 不写 LoRA 触发词，不写模型名，不写“8K、杰作”等空洞修饰；用具体的镜头、光线与材质语言代替。
5. 详细程度与模型相称：文本编码器较小的家族写得紧凑，强语义理解的家族可以写得充分。
6. 视频家族写清主体运动与一个主运镜的起止；音乐家族写清段落结构与情绪走向。

只输出 {"request": {...}, "output": {...}}。
