#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
make-promo.py —— 用 CI 截取的真实界面合成四张 Microsoft Store 宣传图。

规格（来自 TASK.md「AI 软件宣传图制作规则」）：
  - 3840x2160 PNG，16:9，四张独立
  - 暖色系背景（暖阳奶白 -> 浅香槟金径向渐变 + 柔光），禁止冷色、禁止分割线
  - 12 列栅格：左侧 34% 品牌文案区（X 140~1320），右侧 62% 真实截图区（X 1420~3700）
  - 左区五段式：Logo+名称 / 主标题 / 副标题 / 宣传语 / 胶囊标签
  - 右上角 Windows 徽章；四张构图各有侧重，02/03 含局部放大 callout
所有界面截图来自 capture-ui.mjs 的真实 Vue 组件渲染，不虚构任何界面。
"""
import os
import math
from PIL import Image, ImageDraw, ImageFont, ImageFilter

W, H = 3840, 2160
SRC = os.environ.get('PROMO_SRC_DIR', 'promo-src')
OUT = os.environ.get('PROMO_OUT_DIR', 'promo-out')
LOGO = 'src-tauri/icons/app-icon.png'
os.makedirs(OUT, exist_ok=True)

# ---------- 字体（Windows runner 自带微软雅黑）----------
def font(size, bold=False):
    candidates = [
        'C:/Windows/Fonts/msyhbd.ttc' if bold else 'C:/Windows/Fonts/msyh.ttc',
        'C:/Windows/Fonts/msyh.ttc',
        '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf' if bold else '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',
    ]
    for p in candidates:
        if os.path.exists(p):
            return ImageFont.truetype(p, size)
    return ImageFont.load_default()

# ---------- 暖色径向渐变背景（方案 A：暖阳奶白 -> 浅香槟金）----------
def warm_bg():
    img = Image.new('RGB', (W, H))
    px = img.load()
    # 主渐变中心偏右（跟随右侧截图区），暖米白 #FAF6F0 -> 浅香槟金 #F3E5D0
    cx, cy = int(W * 0.62), int(H * 0.48)
    maxr = math.hypot(W, H)
    c0 = (250, 246, 240)  # #FAF6F0
    c1 = (243, 229, 208)  # #F3E5D0
    for y in range(0, H, 4):
        for x in range(0, W, 4):
            d = min(1.0, math.hypot(x - cx, y - cy) / maxr * 1.7)
            # 加一点柔和暖光绕射
            d = d ** 1.25
            r = int(c0[0] * (1 - d) + c1[0] * d)
            g = int(c0[1] * (1 - d) + c1[1] * d)
            b = int(c0[2] * (1 - d) + c1[2] * d)
            for yy in range(y, min(y + 4, H)):
                for xx in range(x, min(x + 4, W)):
                    px[xx, yy] = (r, g, b)
    # 柔光光晕（暖琥珀，低饱和）
    glow = Image.new('RGBA', (W, H), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse([W * 0.55, H * 0.05, W * 1.05, H * 0.55], fill=(250, 205, 150, 46))
    glow = glow.filter(ImageFilter.GaussianBlur(180))
    img = Image.alpha_composite(img.convert('RGBA'), glow)
    # 极淡暖色纸质颗粒（用轻微的暖色点阵，避免纯色死板）
    return img.convert('RGB')

BG = warm_bg()

DARK = (44, 34, 30)      # 深暖棕
TEXT = (31, 29, 27)      # 炭黑
ACCENT = (232, 106, 23)  # 暖橙 #E86A17
AMBER = (217, 119, 6)    # 琥珀金 #D97706
MUTED = (110, 92, 82)    # 暖灰棕

def center_text(d, cx, y, text, f, fill):
    bbox = d.textbbox((0, 0), text, font=f)
    tw = bbox[2] - bbox[0]
    d.text((cx - tw / 2, y), text, font=f, fill=fill)
    return tw

def pill(d, cx, cy, text, f, fg, bg, border):
    bbox = d.textbbox((0, 0), text, font=f)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    padx, pady = 34, 20
    x0, y0 = cx - tw / 2 - padx, cy - th / 2 - pady
    x1, y1 = cx + tw / 2 + padx, cy + th / 2 + pady
    d.rounded_rectangle([x0, y0, x1, y1], radius=(y1 - y0) // 2, fill=bg, outline=border, width=3)
    d.text((x0 + padx, y0 + pady - bbox[1]), text, font=f, fill=fg)
    return x1 - x0

def load_logo(size=110):
    if not os.path.exists(LOGO):
        return None
    im = Image.open(LOGO).convert('RGBA')
    im.thumbnail((size, size), Image.LANCZOS)
    return im

def paste_logo(img, cx, cy, size=110):
    logo = load_logo(size)
    if logo is None:
        return
    img.paste(logo, (int(cx - logo.width / 2), int(cy - logo.height / 2)), logo)

def windows_badge(img):
    d = ImageDraw.Draw(img)
    x0, y0, x1, y1 = W - 500, 70, W - 140, 152
    d.rounded_rectangle([x0, y0, x1, y1], radius=41, fill=(255, 253, 248, 235), outline=(214, 190, 160), width=3)
    # Windows 四格图标（暖棕）
    wx, wy, s, gap = x0 + 46, y0 + 26, 18, 4
    for dx, dy in [(0, 0), (1, 0), (0, 1), (1, 1)]:
        d.rectangle([wx + dx * (s + gap), wy + dy * (s + gap), wx + dx * (s + gap) + s, wy + dy * (s + gap) + s], fill=DARK)
    d.text((x0 + 130, y0 + 18), 'Windows 10 / 11', font=font(38, bold=True), fill=DARK)

def shadow_paste(base, ui, box, radius=22):
    """把真实截图按 box 贴合，带暖调环境投影 + 圆角（无生硬直角）。"""
    x0, y0, x1, y1 = [int(v) for v in box]
    tw, th = x1 - x0, y1 - y0
    im = ui.convert('RGBA')
    im.thumbnail((tw, th), Image.LANCZOS)
    # 居中于 box
    px0 = x0 + (tw - im.width) // 2
    py0 = y0 + (th - im.height) // 2
    # 圆角遮罩
    mask = Image.new('L', (im.width, im.height), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([0, 0, im.width - 1, im.height - 1], radius=radius, fill=255)
    # 暖调投影
    shadow = Image.new('RGBA', (im.width + 80, im.height + 80), (0, 0, 0, 0))
    sm = Image.new('L', (im.width + 80, im.height + 80), 0)
    ImageDraw.Draw(sm).rounded_rectangle([40, 40, 40 + im.width, 40 + im.height], radius=radius, fill=90)
    sm = sm.filter(ImageFilter.GaussianBlur(38))
    shadow.putalpha(sm)
    base.paste(shadow, (px0 - 40, py0 - 40), shadow)
    base.paste(im, (px0, py0), mask)

def local_zoom(base, ui, src_box, dest_box, label):
    """局部放大 callout：从真实截图裁切区域并按比例放大，带暖色高亮边框。"""
    x0, y0, x1, y1 = [int(v) for v in src_box]
    # 防止裁切坐标超出真实截图尺寸导致黑边
    x0, y0 = max(0, x0), max(0, y0)
    x1, y1 = min(ui.width, x1), min(ui.height, y1)
    if x1 <= x0 or y1 <= y0:
        raise ValueError(f"invalid zoom crop: {src_box} vs image {ui.size}")
    crop = ui.crop((x0, y0, x1, y1)).convert('RGBA')
    dx0, dy0, dx1, dy1 = [int(v) for v in dest_box]
    dw, dh = dx1 - dx0, dy1 - dy0
    crop = crop.resize((dw, dh), Image.LANCZOS)
    mask = Image.new('L', (dw, dh), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, dw - 1, dh - 1], radius=16, fill=255)
    glow = Image.new('RGBA', (dw + 24, dh + 24), (0, 0, 0, 0))
    gm = Image.new('L', (dw + 24, dh + 24), 0)
    ImageDraw.Draw(gm).rounded_rectangle([12, 12, 12 + dw, 12 + dh], radius=20, fill=120)
    gm = gm.filter(ImageFilter.GaussianBlur(16))
    glow.putalpha(gm)
    base.paste(glow, (dx0 - 12, dy0 - 12), glow)
    base.paste(crop, (dx0, dy0), mask)
    d = ImageDraw.Draw(base)
    d.rounded_rectangle([dx0, dy0, dx0 + dw, dy0 + dh], radius=16, outline=ACCENT, width=6)
    if label:
        d.rounded_rectangle([dx0, dy0 - 58, dx0 + 300, dy0 - 8], radius=16, fill=ACCENT)
        d.text((dx0 + 20, dy0 - 52), label, font=font(30, bold=True), fill=(255, 255, 255))

def left_brand(img, main_title, sub, slogans, tags, logo_y=150):
    """左侧 34% 品牌文案区五段式排版。"""
    d = ImageDraw.Draw(img)
    CX = 730
    paste_logo(img, CX - 150, logo_y + 20, 108)
    d.text((CX - 70, logo_y + 30), '一键批量印记', font=font(60, bold=True), fill=DARK)

    y = 470
    for line in main_title:
        center_text(d, CX, y, line, font(158, bold=True), DARK if line != main_title[-1] else ACCENT)
        y += 190

    y += 20
    center_text(d, CX, y, sub, font(58), TEXT)
    y += 110

    for i, (s, fs) in enumerate(slogans):
        center_text(d, CX, y, s, font(fs, bold=(i == 0)), TEXT if i != 0 else DARK)
        y += fs + 46

    # 底部胶囊标签：分两行（3+3），保证每行宽度不超出左侧 1180px 安全区
    ty = 1780
    rows = [tags[:3], tags[3:]]
    for row in rows:
        widths = []
        for tag in row:
            bbox = d.textbbox((0, 0), tag, font=font(36))
            widths.append(bbox[2] - bbox[0] + 90)
        total = sum(widths) + 24 * (len(row) - 1)
        # 限制在左区安全范围 [180, 1280] 内居中
        x = max(180, CX - total / 2)
        for tag, w in zip(row, widths):
            pill(d, x + w / 2, ty, tag, font(36), (255, 255, 255), DARK, DARK)
            x += w + 24
        ty += 82

def build(idx, ui, main_title, sub, slogans, tags, layout):
    img = BG.copy()
    left_brand(img, main_title, sub, slogans, tags)
    windows_badge(img)
    if layout == 'single':
        # 01 整体介绍：单张主界面上下居中
        shadow_paste(img, ui, (1440, 500, 3700, 1700), radius=20)
    elif layout == 'focus1':
        # 02 核心功能：完整主界面 + 参数面板局部放大（裁切坐标基于 2x 截图 2880x1800）
        shadow_paste(img, ui, (1440, 340, 3700, 1540), radius=20)
        local_zoom(img, ui, (60, 900, 1450, 1750), (2780, 1500, 3660, 2040), '序号 / 占位符设置')
    elif layout == 'focus2':
        # 03 功能展示：完整主界面 + 预览画布局部放大
        shadow_paste(img, ui, (1440, 340, 3700, 1540), radius=20)
        local_zoom(img, ui, (1500, 850, 2820, 1700), (2740, 1520, 3660, 2040), '所见即所得预览')
    else:
        # 04 使用效果：宽幅主界面 + 处理进度区放大
        shadow_paste(img, ui, (1440, 620, 3700, 1820), radius=20)
        local_zoom(img, ui, (60, 1000, 1300, 1450), (2600, 300, 3660, 800), '批量处理与进度')
    path = os.path.join(OUT, f'宣传图-0{idx}-' + ['软件介绍', '核心功能', '功能展示', '使用效果'][idx - 1] + '.png')
    img.save(path, 'PNG')
    print('saved image:', os.path.basename(path).encode('ascii', 'replace').decode())

def main():
    overview = os.path.join(SRC, 'ui-overview.png')
    wide = os.path.join(SRC, 'ui-wide.png')
    settings = os.path.join(SRC, 'ui-settings.png')
    preview = os.path.join(SRC, 'ui-preview.png')
    if not os.path.exists(overview):
        raise SystemExit('missing ' + overview + ' (run capture-ui.mjs first)')
    ui = Image.open(overview).convert('RGB')
    uiw = Image.open(wide).convert('RGB') if os.path.exists(wide) else ui
    uis = Image.open(settings).convert('RGB') if os.path.exists(settings) else ui
    uip = Image.open(preview).convert('RGB') if os.path.exists(preview) else ui

    tags = ['批量编号', '时间戳', '文件名打标', '实时预览', '本地运行', '原图只读']
    build(1, ui, ['一键批量', '图片印记'], '批量编号 · 时间戳 · 文件名打标，一键完成',
          [('给成批图片快速打标', 48), ('所见即所得，原图只读不改动', 40)], tags, 'single')
    build(2, ui, ['序号与', '占位符'], '固定文字、序号、日期时间自由组合',
          [('{文件名}_{序号}_{日期}', 46), ('起始值 · 补零位数 · 步长可调', 40)], tags, 'focus1')
    build(3, ui, ['九宫格', '与平铺'], '精确定位与整图平铺，样式所见即所得',
          [('九宫格定位 / 平铺全图', 46), ('字号按图宽百分比自适应', 40)], tags, 'focus2')
    build(4, uiw, ['批量处理', '一键导出'], '进度可视、单张失败不中断，原子写入保护原图',
          [('拖入即处理，失败自动汇总', 46), ('导出文件冲突自动加序号', 40)], tags, 'result')

if __name__ == '__main__':
    main()
