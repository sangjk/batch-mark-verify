/* =============================================================================
 * stamp.ts —— 批量印记纯逻辑（零依赖，预览与导出共用同一绘制函数）
 *   1. 占位符解析：{文件名}/{序号}/{日期}/{修改时间} 及英文别名
 *   2. 序号：起始值 / 补零位数 / 步长 / 溢出自动扩展
 *   3. Canvas 绘制：九宫格 + 自由拖动 + 平铺、描边/阴影/旋转/透明度/百分比字号
 *   4. 日期格式化 / 输出编码
 * 所有函数均为纯计算或针对传入 canvas 操作，不碰文件系统、不含界面文案。
 * ========================================================================== */

/** 印记样式参数（字号与边距均为相对图片宽度的百分比，保证不同尺寸观感一致） */
export interface StampStyle {
  fontFamily: string
  fontSizePct: number
  color: string
  opacity: number
  stroke: boolean
  strokeColor: string
  strokeWidthPct: number
  shadow: boolean
  shadowColor: string
  shadowBlurPct: number
  shadowOffsetPct: number
  rotation: number
  position: 'tl' | 'tc' | 'tr' | 'ml' | 'mc' | 'mr' | 'bl' | 'bc' | 'br' | 'free'
  tile: boolean
  tileGapXPct: number
  tileGapYPct: number
  freeX: number
  freeY: number
  marginPct: number
}

export const DEFAULT_STYLE: StampStyle = {
  fontFamily: 'Microsoft YaHei, SimHei, sans-serif',
  fontSizePct: 4,
  color: '#ffffff',
  opacity: 60,
  stroke: false,
  strokeColor: '#000000',
  strokeWidthPct: 8,
  shadow: false,
  shadowColor: '#000000',
  shadowBlurPct: 20,
  shadowOffsetPct: 5,
  rotation: 0,
  position: 'br',
  tile: false,
  tileGapXPct: 22,
  tileGapYPct: 18,
  freeX: 0.5,
  freeY: 0.5,
  marginPct: 3,
}

/** 印记内容配置 */
export interface StampContent {
  template: string
  seqStart: number
  seqDigits: number
  seqStep: number
  dateFormat: string
  customValues: string[] // 数据列（每行一个值），按文件顺序取；空数组表示不用
}

export const DEFAULT_CONTENT: StampContent = {
  template: '{文件名}_{序号}_{日期}',
  seqStart: 1,
  seqDigits: 3,
  seqStep: 1,
  dateFormat: 'YYYYMMDD',
  customValues: [],
}

/** 已知占位符（中英别名 → 语义） */
const TOKEN_ALIASES: Record<string, string> = {
  文件名: 'name', filename: 'name', file: 'name', name: 'name',
  序号: 'seq', index: 'seq', number: 'seq', seq: 'seq',
  日期: 'date', time: 'date', date: 'date', now: 'date',
  修改时间: 'mtime', modified: 'mtime', mtime: 'mtime',
  自定义: 'custom', value: 'custom', custom: 'custom', column: 'custom',
}

export type TokenKind = 'name' | 'seq' | 'date' | 'mtime' | 'custom'

export interface ParsedPart {
  type: 'text' | 'token'
  value: string
  kind?: TokenKind
}

/** 解析模板：返回片段列表与未识别占位符（预览标红、生成前拦截用） */
export function parseTemplate(template: string): { parts: ParsedPart[]; unknown: string[] } {
  const parts: ParsedPart[] = []
  const unknown: string[] = []
  const re = /\{([^{}]+)\}/g
  let last = 0
  let m: RegExpExecArray | null
  while ((m = re.exec(template)) !== null) {
    if (m.index > last) parts.push({ type: 'text', value: template.slice(last, m.index) })
    const raw = m[1].trim()
    const key = raw.toLowerCase()
    const kind = TOKEN_ALIASES[key]
    if (kind) {
      parts.push({ type: 'token', value: raw, kind: kind as TokenKind })
    } else {
      parts.push({ type: 'token', value: raw, kind: undefined })
      if (!unknown.includes(raw)) unknown.push(raw)
    }
    last = re.lastIndex
  }
  if (last < template.length) parts.push({ type: 'text', value: template.slice(last) })
  return { parts, unknown }
}

export interface StampContext {
  fileName: string
  seq: number
  seqDigits: number
  seqOverflow: boolean
  date: number
  modified: number
  customValue: string
}

/** 序号格式化：位数不足自动扩展（如 3 位 999→1000 显示为 1000 并标记溢出） */
export function formatSeq(seq: number, digits: number): { text: string; overflow: boolean } {
  const raw = String(Math.max(0, Math.floor(seq)))
  const overflow = raw.length > digits
  return { text: overflow ? raw : raw.padStart(digits, '0'), overflow }
}

/** 日期格式化：支持 YYYY / MM / DD / HH / mm / ss 任意组合 */
export function formatDate(ts: number, fmt: string): string {
  const d = new Date(ts)
  const pad = (n: number) => String(n).padStart(2, '0')
  return (fmt || 'YYYYMMDD')
    .replace(/YYYY/g, String(d.getFullYear()))
    .replace(/MM/g, pad(d.getMonth() + 1))
    .replace(/DD/g, pad(d.getDate()))
    .replace(/HH/g, pad(d.getHours()))
    .replace(/mm/g, pad(d.getMinutes()))
    .replace(/ss/g, pad(d.getSeconds()))
}

/** 根据模板与上下文生成最终印记文字 */
export function buildStampText(template: string, ctx: StampContext, dateFormat: string): string {
  const { parts } = parseTemplate(template)
  const seq = formatSeq(ctx.seq, ctx.seqDigits)
  const valueOf = (kind?: TokenKind): string => {
    switch (kind) {
      case 'name': return ctx.fileName
      case 'seq': return seq.text
      case 'date': return formatDate(ctx.date, dateFormat)
      case 'mtime': return formatDate(ctx.modified, dateFormat)
      case 'custom': return ctx.customValue
      default: return ''
    }
  }
  return parts.map((p) => (p.type === 'text' ? p.value : valueOf(p.kind))).join('')
}

/** 前 5 张序号预览文本 */
export function previewSeqs(content: StampContent, count = 5): string[] {
  const out: string[] = []
  for (let i = 0; i < count; i++) {
    const seq = content.seqStart + i * content.seqStep
    out.push(formatSeq(seq, content.seqDigits).text)
  }
  return out
}

/** 在给定 canvas 上绘制印记（预览与导出共用，保证 WYSIWYG） */
export function drawStamp(canvas: HTMLCanvasElement, text: string, style: StampStyle): void {
  const ctx = canvas.getContext('2d')
  if (!ctx || !text) return
  const W = canvas.width
  const H = canvas.height
  const fontSize = Math.max(6, Math.round(W * style.fontSizePct / 100))
  const margin = Math.round(W * style.marginPct / 100)

  ctx.save()
  ctx.globalAlpha = Math.max(0, Math.min(100, style.opacity)) / 100
  ctx.font = `${fontSize}px ${style.fontFamily || 'sans-serif'}`
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  ctx.fillStyle = style.color
  if (style.stroke) {
    ctx.strokeStyle = style.strokeColor
    ctx.lineWidth = Math.max(1, Math.round(fontSize * style.strokeWidthPct / 100))
    ctx.lineJoin = 'round'
  }
  if (style.shadow) {
    ctx.shadowColor = style.shadowColor
    ctx.shadowBlur = Math.round(fontSize * style.shadowBlurPct / 100)
    const off = Math.round(fontSize * style.shadowOffsetPct / 100)
    ctx.shadowOffsetX = off
    ctx.shadowOffsetY = off
  }

  const paint = (x: number, y: number, rotDeg: number) => {
    ctx.save()
    ctx.translate(x, y)
    if (rotDeg) ctx.rotate(rotDeg * Math.PI / 180)
    if (style.stroke) ctx.strokeText(text, 0, 0)
    ctx.fillText(text, 0, 0)
    ctx.restore()
  }

  if (style.tile) {
    const stepX = Math.max(fontSize * 1.2, Math.round(W * style.tileGapXPct / 100))
    const stepY = Math.max(fontSize * 1.2, Math.round(H * style.tileGapYPct / 100))
    for (let y = stepY / 2; y < H; y += stepY) {
      for (let x = stepX / 2; x < W; x += stepX) {
        paint(x, y, style.rotation)
      }
    }
  } else if (style.position === 'free') {
    paint(Math.round(style.freeX * W), Math.round(style.freeY * H), style.rotation)
  } else {
    const col = style.position[1]
    const row = style.position[0]
    const x = col === 'l' ? margin + fontSize : col === 'r' ? W - margin - fontSize : W / 2
    const y = row === 't' ? margin + fontSize / 2 : row === 'b' ? H - margin - fontSize / 2 : H / 2
    paint(x, y, style.rotation)
  }
  ctx.restore()
}

/** 从 data URL 解码为 Image（预览用） */
export function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image()
    img.onload = () => resolve(img)
    img.onerror = () => reject(new Error('image decode failed'))
    img.src = src
  })
}

/** 超大图片（>10000px 任一边）自动缩小处理尺寸，不崩溃 */
export function safeDimensions(w: number, h: number, max = 10000): { w: number; h: number; shrunk: boolean } {
  if (w <= max && h <= max) return { w, h, shrunk: false }
  const scale = Math.min(max / w, max / h)
  return { w: Math.max(1, Math.round(w * scale)), h: Math.max(1, Math.round(h * scale)), shrunk: true }
}

/** Canvas → data URL（保持原格式或统一指定；JPEG/WebP 质量可调） */
export function canvasToDataUrl(
  canvas: HTMLCanvasElement,
  format: 'jpg' | 'png' | 'webp',
  quality: number,
): string {
  const mime = format === 'jpg' ? 'image/jpeg' : format === 'webp' ? 'image/webp' : 'image/png'
  return canvas.toDataURL(mime, Math.max(0, Math.min(1, quality / 100)))
}

/** 输出格式：保持原格式时按扩展名映射，TIFF/GIF 统一转 PNG（仅首帧） */
export function resolveOutputFormat(ext: string, unify: 'keep' | 'jpg' | 'png' | 'webp'): 'jpg' | 'png' | 'webp' {
  if (unify !== 'keep') return unify
  const e = ext.toLowerCase()
  if (e === 'jpg' || e === 'jpeg') return 'jpg'
  if (e === 'webp') return 'webp'
  return 'png'
}
