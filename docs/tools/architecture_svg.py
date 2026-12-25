"""Draw the README architecture diagram as a standalone SVG.

Usage:
    python3 docs/tools/architecture_svg.py docs/_static/readme/architecture.svg en
    python3 docs/tools/architecture_svg.py docs/_static/readme/architecture.zh-CN.svg zh-CN
"""
import sys

OUT = sys.argv[1]
LANG = sys.argv[2] if len(sys.argv) > 2 else "en"

ZH = {
    "CinemaOS architecture": "CinemaOS 总体架构",
    "PLAN": "规划", "PRODUCE": "制作", "EDIT": "剪辑与", "AND LEARN": "学习",
    "Brief": "创作简报",
    "Director": "总导演", "external LLM": "外部大模型",
    "production planning": "制作规划",
    "deterministic checks": "确定性校验",
    "family compilers": "家族编译器",
    "prompts, references, workflows": "提示词、参考与工作流",
    "Inference platform": "推理平台", "model API": "模型接口",
    "Generative models": "生成模型", "video, image, audio": "视频、图像、音频",
    "Footage store": "素材库", "immutable takes": "不可变的素材",
    "Dailies": "样片", "VLM logging": "VLM 标注",
    "usable ranges, actions, defects": "可用区间、动作与缺陷",
    "Editing room": "剪辑室", "grammar + music map": "电影语法 + Music Map",
    "Finishing": "后期", "picture + sound": "画面与声音",
    "Film": "成片", "versioned cuts": "带版本的剪辑",
    "Experience store": "经验库", "production records": "制作记录",
    "decisions and outcomes": "决策与结果",
    "gaps and reshoots": "缺口与补拍",
    "continual training": "持续训练",
}


def tr(s):
    return ZH.get(s, s) if LANG == "zh-CN" else s


W, H = 1220, 500
BW, BH = 170, 60
ROW = [70, 240, 410]
INK, BG, BOX, LINE, RED, MUTED = "#0b1f3a", "#fbfbfa", "#eef3fa", "#3a4f6e", "#c4102d", "#6b7a90"
if LANG == "zh-CN":
    FONT = "PingFang SC, Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC, Helvetica, Arial, sans-serif"
else:
    FONT = "Helvetica Neue, Helvetica, Arial, sans-serif"


def X(i):
    return 150 + i * 210


o = [
    f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}" font-family="{FONT}">',
    f"<title>{tr('CinemaOS architecture')}</title>",
    f"""<defs>
<marker id="a" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" fill="{LINE}"/></marker>
<marker id="r" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0 L10,5 L0,10 z" fill="{RED}"/></marker>
</defs>""",
    f'<rect x="0.5" y="0.5" width="{W-1}" height="{H-1}" rx="10" fill="{BG}" stroke="#d9e1ec"/>',
]


def box(i, r, title, sub, dark=False, accent=False):
    x, y = X(i), ROW[r]
    fill = INK if dark else BOX
    stroke = RED if accent else INK
    tc = BG if dark else INK
    sc = "#b5c8e3" if dark else MUTED
    o.append(f'<rect x="{x}" y="{y}" width="{BW}" height="{BH}" rx="6" fill="{fill}" stroke="{stroke}" stroke-width="1.3"/>')
    if sub:
        o.append(f'<text x="{x+BW/2}" y="{y+25}" text-anchor="middle" font-size="17" font-weight="700" fill="{tc}">{tr(title)}</text>')
        o.append(f'<text x="{x+BW/2}" y="{y+46}" text-anchor="middle" font-size="14" fill="{sc}">{tr(sub)}</text>')
    else:
        o.append(f'<text x="{x+BW/2}" y="{y+36}" text-anchor="middle" font-size="17" font-weight="700" fill="{tc}">{tr(title)}</text>')


def path(pts, red=False, dash=False):
    d = "M" + " L".join(f"{x},{y}" for x, y in pts)
    c = RED if red else LINE
    da = ' stroke-dasharray="5 4"' if dash else ""
    o.append(f'<path d="{d}" fill="none" stroke="{c}" stroke-width="1.4"{da} marker-end="url(#{"r" if red else "a"})"/>')


def label(x, y, t, red=False):
    t = tr(t)
    w = sum(14 if ord(ch) > 0x2E80 else 7.3 for ch in t) + 16
    o.append(f'<rect x="{x-w/2}" y="{y-11}" width="{w}" height="22" rx="3" fill="{BG}"/>')
    o.append(f'<text x="{x}" y="{y+5}" text-anchor="middle" font-size="13.5" fill="{RED if red else MUTED}">{t}</text>')


def row_label(r, lines):
    for k, t in enumerate(lines):
        o.append(f'<text x="24" y="{ROW[r]+34+16*k}" font-size="12.5" letter-spacing="1.4" font-weight="700" fill="{MUTED}">{tr(t)}</text>')


row_label(0, ["PLAN"])
row_label(1, ["PRODUCE"])
row_label(2, ["EDIT", "AND LEARN"])

# Plan
box(0, 0, "Brief", "")
box(1, 0, "Director", "external LLM")
box(2, 0, "Cinema-9B", "production planning", dark=True)
box(3, 0, "Cinema Validator", "deterministic checks")
box(4, 0, "Cinema IR", "family compilers")
for i in range(4):
    path([(X(i) + BW, ROW[0] + BH / 2), (X(i + 1) - 2, ROW[0] + BH / 2)])
ya = (ROW[0] + BH + ROW[1]) / 2
path([(X(4) + BW / 2, ROW[0] + BH), (X(4) + BW / 2, ya), (X(0) + BW / 2, ya), (X(0) + BW / 2, ROW[1] - 2)])
label((X(0) + X(4)) / 2 + BW / 2, ya, "prompts, references, workflows")

# Produce
box(0, 1, "Inference platform", "model API")
box(1, 1, "Generative models", "video, image, audio")
box(2, 1, "Footage store", "immutable takes")
box(3, 1, "Dailies", "VLM logging")
for i in range(3):
    path([(X(i) + BW, ROW[1] + BH / 2), (X(i + 1) - 2, ROW[1] + BH / 2)])
yb = (ROW[1] + BH + ROW[2]) / 2
path([(X(3) + BW / 2, ROW[1] + BH), (X(3) + BW / 2, yb), (X(0) + BW / 2, yb), (X(0) + BW / 2, ROW[2] - 2)])
label((X(0) + X(3)) / 2 + BW / 2, yb, "usable ranges, actions, defects")

# Edit and learn
box(0, 2, "Editing room", "grammar + music map")
box(1, 2, "Finishing", "picture + sound")
box(2, 2, "Film", "versioned cuts")
box(4, 2, "Experience store", "production records", accent=True)
for i in range(2):
    path([(X(i) + BW, ROW[2] + BH / 2), (X(i + 1) - 2, ROW[2] + BH / 2)])
path([(X(2) + BW, ROW[2] + BH / 2), (X(4) - 2, ROW[2] + BH / 2)], red=True, dash=True)
label((X(2) + BW + X(4)) / 2, ROW[2] + BH / 2, "decisions and outcomes", red=True)

# Feedback loops along the top lane
yt = 30
path([(X(0), ROW[2] + BH / 2), (132, ROW[2] + BH / 2), (132, yt), (X(1) + BW / 2, yt), (X(1) + BW / 2, ROW[0] - 2)], red=True)
label((132 + X(1) + BW / 2) / 2, yt, "gaps and reshoots", red=True)
path([(X(4) + BW, ROW[2] + BH / 2), (1192, ROW[2] + BH / 2), (1192, yt), (X(2) + BW / 2, yt), (X(2) + BW / 2, ROW[0] - 2)], red=True, dash=True)
label((1192 + X(2) + BW / 2) / 2, yt, "continual training", red=True)

o.append("</svg>")
with open(OUT, "w", encoding="utf-8") as f:
    f.write("\n".join(o) + "\n")
