/**
 * capture-ui.mjs —— CI 内用 Playwright 截取真实前端界面（非 AI 虚构界面）
 *
 * 内置 Node 静态服务器服务 npm run build 产出的 dist/，避免依赖 vite dev 进程。
 * 注入 __TAURI_INTERNALS__.invoke 模拟：scan_images/read_image 返回项目 public/ 下
 * 真实存在的 PNG（logo / 支付二维码），其余命令返回安全默认值。
 * 所有界面元素、样式、布局均来自真实 Vue 组件，图片为项目自有真实素材。
 *
 * 输出：promo-src/ui-*.png
 */
import { chromium } from 'playwright'
import http from 'node:http'
import fs from 'node:fs'
import path from 'node:path'

const OUT = process.env.PROMO_SRC_DIR || 'promo-src'
const DIST = path.resolve('dist')
fs.mkdirSync(OUT, { recursive: true })
if (!fs.existsSync(DIST)) throw new Error('dist/ not found; run npm run build first')

// ---------- 内置静态服务器 ----------
const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8', '.png': 'image/png', '.jpg': 'image/jpeg',
  '.svg': 'image/svg+xml', '.ico': 'image/x-icon', '.json': 'application/json',
  '.woff': 'font/woff', '.woff2': 'font/woff2', '.ttf': 'font/ttf',
}
const server = http.createServer((req, res) => {
  let rel = decodeURIComponent((req.url || '/').split('?')[0])
  if (rel === '/') rel = '/index.html'
  let file = path.join(DIST, rel)
  if (!file.startsWith(DIST) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
    // SPA 回退到 index.html（本应用无路由，主要是图标等相对路径容错）
    file = path.join(DIST, 'index.html')
  }
  res.writeHead(200, { 'Content-Type': MIME[path.extname(file)] || 'application/octet-stream' })
  fs.createReadStream(file).pipe(res)
})
await new Promise((resolve) => server.listen(1420, '127.0.0.1', resolve))
console.log('static server ready on 127.0.0.1:1420')

// ---------- 真实图片素材 ----------
const REAL_IMAGES = ['logo.png', 'pay/weixin.png', 'pay/zhifubao.png']
function imgMeta(rel) {
  const abs = path.join('public', rel)
  const buf = fs.readFileSync(abs)
  return {
    rel: 'public/' + rel,
    dataUrl: `data:image/png;base64,${buf.toString('base64')}`,
    name: path.basename(rel),
    ext: 'png',
    size: buf.length,
    modified: Math.floor(Date.now() / 1000) - 86400,
  }
}
const IMAGES = REAL_IMAGES.filter((r) => fs.existsSync(path.join('public', r))).map(imgMeta)
if (!IMAGES.length) throw new Error('no real images found under public/')

try {
  const browser = await chromium.launch()
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    deviceScaleFactor: 2,
    locale: 'zh-CN',
  })
  const page = await context.newPage()

  await page.addInitScript((images) => {
    window.__TAURI_INTERNALS__ = {
      invoke: async (cmd, args) => {
        switch (cmd) {
          case 'scan_images':
            return images.map((i) => ({ path: i.rel, name: i.name, ext: i.ext, size: i.size, modified: i.modified }))
          case 'read_image': {
            const hit = images.find((i) => i.rel === args?.path)
            return hit ? hit.dataUrl : images[0].dataUrl
          }
          case 'license_load':
            return { orderId: 'demo', machine: 'demo', signature: 'demo', createdAt: 0 }
          case 'settings_load':
            return { closeBehavior: 'tray', locale: 'zh-CN' }
          case 'app_ready': case 'set_app_locale': case 'window_save_state':
            return null
          case 'vmq_public_config':
            return { apiHost: 'https://example.invalid', appId: 'app_demo' }
          default:
            return null
        }
      },
    }
  }, IMAGES)

  page.on('console', (msg) => {
    if (msg.type() === 'error') console.error('[page error]', msg.text())
  })

  await page.goto('http://127.0.0.1:1420/?promo=1', { waitUntil: 'networkidle', timeout: 60000 })
  await page.waitForFunction(() => typeof window.__promoAddFiles === 'function', { timeout: 30000 })
  await page.evaluate((paths) => window.__promoAddFiles(paths), IMAGES.map((i) => i.rel))
  await page.waitForTimeout(2000)

  // 截图 1：整体界面
  await page.screenshot({ path: path.join(OUT, 'ui-overview.png') })

  // 截图 2：参数面板（第一个 fieldset）
  const panel = page.locator('fieldset').first()
  if (await panel.count()) await panel.screenshot({ path: path.join(OUT, 'ui-settings.png') })

  // 截图 3：预览区（canvas 父容器）
  const canvas = page.locator('canvas').first()
  if (await canvas.count()) await canvas.locator('xpath=..').screenshot({ path: path.join(OUT, 'ui-preview.png') })

  // 截图 4：宽幅整页
  await page.setViewportSize({ width: 1600, height: 1000 })
  await page.waitForTimeout(600)
  await page.screenshot({ path: path.join(OUT, 'ui-wide.png') })

  console.log('captured:', fs.readdirSync(OUT).filter((f) => f.endsWith('.png')).join(', '))
  await browser.close()
} finally {
  server.close()
}
