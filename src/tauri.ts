/* =============================================================================
 * tauri.ts —— Tauri 运行时桥接层（轻量封装，零额外依赖）
 *
 * 设计要点：
 *   - isTauri()      判断是否运行在 Tauri/WebView2 内（而非纯浏览器 / vite dev）
 *   - invokeSafe()   安全调用 Rust 指令：非 Tauri 环境或调用失败时返回 null，绝不抛错
 *   - 所有「会接触密钥 / 落盘」的能力都走 Rust 侧指令，前端只拿结果
 *
 * 凭据安全：V免签 appSecret 只存在于 Rust 侧（src-tauri/src/lib.rs），前端通过
 * vmqSign() 拿到签名结果，永远看不到密钥原文。
 * ========================================================================== */
import { invoke } from '@tauri-apps/api/core'

/** 是否运行在 Tauri 运行时（WebView2 内），而非纯浏览器 */
export function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

/** 安全 invoke：非 Tauri 环境返回 null，调用失败也返回 null，不抛错 */
export async function invokeSafe<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null> {
  if (!isTauri()) return null
  try {
    return await invoke<T>(cmd, args)
  } catch (e) {
    if (import.meta.env.DEV) console.warn(`[tauri] invoke(${cmd}) 失败:`, e)
    return null
  }
}

// ── V免签 凭据（appSecret 仅在 Rust 侧，前端永远拿不到）────────────────────
export interface VmqPublicConfig {
  apiHost: string
  appId: string
}
/** 获取对外公开配置（不含 appSecret） */
export function vmqPublicConfig(): Promise<VmqPublicConfig | null> {
  return invokeSafe<VmqPublicConfig>('vmq_public_config')
}
/**
 * 由 Rust 侧用 appSecret 计算签名，前端不接触密钥。
 * kind: create => params = [payId, param, type, amount]
 *       check / close => params = [orderId]
 */
export function vmqSign(kind: 'create' | 'check' | 'close', params: string[]): Promise<string | null> {
  return invokeSafe<string>('vmq_sign', { kind, params })
}

/**
 * 由 Rust 侧（reqwest）转发 V免签 API 请求，绕开 WebView/浏览器 CORS 限制。
 * 返回原始 HTTP status 与响应体文本，由 vmq.ts 负责解析 JSON 与业务 code 判定。
 */
export interface VmqProxyResp {
  status: number
  body: string
}
export function vmqProxy(args: {
  path: string
  method?: string
  headers?: Record<string, string>
  body?: string | null
}): Promise<VmqProxyResp> {
  return invoke<VmqProxyResp>('vmq_proxy', args)
}

// ── 授权凭证（支付成功后落盘，重启不丢）──────────────────────────────────
export interface LicenseRecord {
  orderId: string
  machine: string
  signature: string
  createdAt: number
}
/** 传入服务端订单号即可，机器绑定 + 签名由 Rust 侧完成（防篡改 / 防止拷贝到其他机器） */
export function licenseSave(orderId: string) {
  return invokeSafe('license_save', { orderId })
}
export function licenseLoad(): Promise<LicenseRecord | null> {
  return invokeSafe<LicenseRecord>('license_load')
}
export function licenseClear() {
  return invokeSafe('license_clear')
}

// ── 窗口状态记忆（位置 / 尺寸 / 最大化）────────────────────────────────────
export interface WindowState {
  x: number
  y: number
  w: number
  h: number
  maximized: boolean
}
export function windowSaveState(s: WindowState) {
  return invokeSafe('window_save_state', {
    x: s.x,
    y: s.y,
    w: s.w,
    h: s.h,
    maximized: s.maximized,
  })
}
export function windowLoadState(): Promise<WindowState | null> {
  return invokeSafe<WindowState>('window_load_state')
}

// ── 应用设置（关闭行为：最小化到托盘 / 直接退出）──────────────────────────
export interface AppSettings {
  closeBehavior: 'tray' | 'quit'
}
export function settingsSave(s: AppSettings) {
  return invokeSafe('settings_save', { closeBehavior: s.closeBehavior })
}
export function settingsLoad(): Promise<AppSettings | null> {
  return invokeSafe<AppSettings>('settings_load')
}

// ── 语言同步（托盘菜单跟随界面语言，i18n 全覆盖、无硬编码文案）────────────
export function setAppLocale(locale: string) {
  return invokeSafe('set_app_locale', { locale })
}

// ── 启动白屏优化：首帧渲染完成后通知 Rust 显示窗口（窗口 visible:false 启动）──
export function appReady() {
  return invokeSafe('app_ready')
}

// ── 离线激活码（英文支付弹窗用；验证逻辑全部在 Rust 侧，规范见 yingwenzhifutanchaungduijie.txt）──
// 与 vmqProxy 一样直接抛真实错误（非 Tauri 环境 reject），不用 invokeSafe 吞错
export type ActivationStatus =
  | 'valid'
  | 'invalid_format'
  | 'invalid_charset'
  | 'invalid_signature'
  | 'invalid_future_code'
  | 'expired'
export function activationVerify(code: string): Promise<ActivationStatus> {
  return invoke<ActivationStatus>('activation_verify', { code })
}

// ── 系统默认浏览器打开外部链接；非 Tauri 环境回退 window.open ──
export async function openExternal(url: string): Promise<void> {
  if (!isTauri()) {
    window.open(url, '_blank', 'noopener')
    return
  }
  return invoke('open_external', { url })
}

// ── 批量印记：文件扫描 / 读取 / 原子写入（均为 Tauri 命令，非 Tauri 环境 reject）──
export interface ImageFileInfo {
  path: string
  name: string
  ext: string
  size: number
  modified: number
}
/** 拖入的文件/文件夹路径 → 图片清单（recursive 控制是否递归子文件夹） */
export function scanImages(paths: string[], recursive: boolean): Promise<ImageFileInfo[]> {
  return invoke<ImageFileInfo[]>('scan_images', { paths, recursive })
}
/** 读取单个图片为 data URL（data:<mime>;base64,...），供 Canvas 解码 */
export function readImage(path: string): Promise<string> {
  return invoke<string>('read_image', { path })
}
/** 原子写入处理结果；冲突自动加序号，返回实际写入路径 */
export function saveImage(args: {
  outDir: string
  baseName: string
  ext: string
  dataUrl: string
}): Promise<string> {
  return invoke<string>('save_image', args)
}
/** 原生拖放事件监听：返回取消监听函数（Tauri WebView2 下有效） */
export async function onFileDrop(handler: (paths: string[]) => void): Promise<() => void> {
  const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow')
  const win = getCurrentWebviewWindow()
  const unlisten = await win.onDragDropEvent((event) => {
    if (event.payload.type === 'drop') handler(event.payload.paths)
  })
  return unlisten
}
