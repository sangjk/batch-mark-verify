/**
 * capture-ui.mjs —— CI 内用 Playwright 截取真实前端界面（非 AI 虚构界面）
 *
 * 原理：启动 vite dev server 后，用 Playwright 打开真实页面。为了让客户区
 * 呈现真实图片内容，注入 window.__TAURI_INTERNALS__.invoke 的模拟实现：
 *   - scan_images : 返回项目 public/ 下真实存在的 PNG（logo.png / pay/*.png）
 *   - read_image  : 返回这些图片的真实 data URL（fs 读取 + base64）
 * 其余命令返回安全默认值。所有界面元素、样式、布局均来自真实 Vue 组件，
 * 图片数据均为项目自有真实素材，不虚构任何功能或按钮。
 *
 * 输出：promo-src/ui-*.png（供 make-promo.py 合成四张商店宣传图）
 */
import { chromium } from 'playwright'
import fs from 'node:fs'
import path from 'node:path'

const OUT = process.env.PROMO_SRC_DIR || 'promo-src'
const BASE = process.env.PROMO_BASE_URL || 'http://127.0.0.1:1420'
fs.mkdirSync(OUT, { recursive: true })

// 项目内真实图片素材（相对仓库根），用于填充文件列表与预览画布
const REAL_IMAGES = [
  'public/logo.png',
  'public/pay/weixin.png',
  'public/pay/zhifubao.png',
]
const mimeFor = (p) => (p.toLowerCase().endsWith('.png') ? 'image/png' : 'image/jpeg')
function imgMeta(rel) {
  const abs = path.resolve(rel)
  const buf = fs.readFileSync(abs)
  return {
    rel,
    dataUrl: `data:${mimeFor(rel)};base64,${buf.toString('base64')}`,
    name: path.basename(rel),
    ext: path.extname(rel).slice(1),
    size: buf.length,
    modified: Math.floor(Date.now() / 1000) - 86400,
  }
}
const IMAGES = REAL_IMAGES.filter((r) => fs.existsSync(r)).map(imgMeta)
if (!IMAGES.length) throw new Error('no real images found under public/')

const browser = await chromium.launch()
const context = await browser.newContext({
  viewport: { width: 1440, height: 900 },
  deviceScaleFactor: 2,
  locale: 'zh-CN',
})
const page = await context.newPage()

// 注入 Tauri invoke 模拟：仅在浏览器 dev 截图环境生效，不改应用源码
await page.addInitScript((images) => {
  const win = window
  win.__TAURI_INTERNALS__ = {
    invoke: async (cmd, args) => {
      switch (cmd) {
        case 'scan_images':
          return images.map((i) => ({
            path: i.rel,
            name: i.name,
            ext: i.ext,
            size: i.size,
            modified: i.modified,
          }))
        case 'read_image': {
          const hit = images.find((i) => i.rel === args?.path)
          return hit ? hit.dataUrl : images[0].dataUrl
        }
        case 'license_load':
          return { orderId: 'demo', machine: 'demo', signature: 'demo', createdAt: 0 }
        case 'settings_load':
          return { closeBehavior: 'tray', locale: 'zh-CN' }
        case 'app_ready':
        case 'set_app_locale':
        case 'window_save_state':
          return null
        case 'vmq_public_config':
          return { apiHost: 'https://example.invalid', appId: 'app_demo' }
        default:
          return null
      }
    },
    // 让 isTauri() 返回 true，从而走 invoke 分支（而非浏览器回退）
    __tauri_invoke__: true,
  }
}, IMAGES)

page.on('console', (msg) => {
  if (msg.type() === 'error') console.error('[page error]', msg.text())
})

await page.goto(BASE, { waitUntil: 'networkidle', timeout: 60000 })
await page.waitForTimeout(2500)

// 通过组件在 dev 模式暴露的测试钩子，加载真实图片素材，
// 让文件列表与预览画布呈现真实内容（不是虚构数据）。
await page.waitForFunction(() => typeof window.__promoAddFiles === 'function', { timeout: 30000 })
await page.evaluate((paths) => window.__promoAddFiles(paths), IMAGES.map((i) => i.rel))

// 等待 mock 的 scan_images/read_image 与 Canvas 绘制完成
await page.waitForTimeout(1800)

// 截图 1：整体界面（真实组件 + 真实样式）
await page.screenshot({ path: path.join(OUT, 'ui-overview.png') })

// 截图 2：聚焦参数面板（左侧配置区）
const panel = page.locator('fieldset').first()
if (await panel.count()) {
  await panel.screenshot({ path: path.join(OUT, 'ui-settings.png') })
}

// 截图 3：聚焦预览区（canvas 所在容器）
const canvasBox = page.locator('canvas').first()
if (await canvasBox.count()) {
  const parent = canvasBox.locator('xpath=..')
  await parent.screenshot({ path: path.join(OUT, 'ui-preview.png') })
}

// 截图 4：带模拟数据的高分辨率整页（用于效果展示）
await page.setViewportSize({ width: 1600, height: 1000 })
await page.waitForTimeout(600)
await page.screenshot({ path: path.join(OUT, 'ui-wide.png') })

console.log('captured:', fs.readdirSync(OUT).filter((f) => f.endsWith('.png')).join(', '))
await browser.close()
