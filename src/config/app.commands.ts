/* =============================================================================
 * app.commands.ts —— 软件「命令与菜单」对接文件（完整版加功能就改这里）
 *
 * ── 完整版开发只需做三件事 ──────────────────────────────────────────────
 *   1. 改 src/config/app.config.ts：软件身份 / 界面 / 支付定价
 *   2. 改本文件：在 setupCommands 里注册业务命令；需要新菜单就加到 extraMenus
 *   3. 客户区：业务组件放 src/App.vue 的 <BaseWindow> 默认插槽
 *
 * 命令 id 命名约定：'file.*' / 'edit.*' / 'view.*' / 'app.*' …（避开框架保留的
 * 'win.*' / 'shell.*'，那两类框架永远优先执行，业务改不动）。框架不认识的命令
 * 才会走到 setupCommands 注册的处理器，或最终冒泡到 @command。
 * ========================================================================== */
import type { MenuDef } from '../layouts/BaseWindow.vue'
import type BaseWindow from '../layouts/BaseWindow.vue'
import { t } from '../i18n'
import { openExternal } from '../tauri'
import { appConfig, CONTACT_QQ, QQ_CHAT_URL } from './app.config'

/**
 * 复制文本到剪贴板。
 * 优先 navigator.clipboard；Tauri 的 WebView2 下它可能不可用（非安全上下文 /
 * 无权限），故回退到 textarea + execCommand('copy')，复制失败也绝不抛错。
 * （导出供 QqSupport 等组件复用）
 */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text)
      return true
    }
  } catch {
    /* 继续走回退方案 */
  }
  try {
    const ta = document.createElement('textarea')
    ta.value = text
    ta.style.position = 'fixed'
    ta.style.top = '-1000px'
    ta.style.opacity = '0'
    document.body.appendChild(ta)
    ta.select()
    const ok = document.execCommand('copy')
    document.body.removeChild(ta)
    return ok
  } catch {
    return false
  }
}

/** 命令处理器可拿到的上下文：窗口实例 + 打开收银台 */
export interface CommandContext {
  /** BaseWindow 实例：可调 runCommand / setStatus / addMenu / openAbout 等 */
  win: InstanceType<typeof BaseWindow>
  /** 打开支付收银台（配置见 app.config.ts） */
  openPay: () => void
}

/**
 * 命令 id → 处理函数。完整版加功能 = 在这里加一行：
 *   'app.export': () => { /* 导出逻辑 *\/ }
 * 菜单项里把 id 写成 'app.export' 即自动连上。
 */
export function setupCommands(ctx: CommandContext): Record<string, (id: string) => void> {
  return {
    // 文件类
    'file.new': () => console.info('[功能] 新建文件（待实现）'),
    'file.open': () => console.info('[功能] 打开项目（待实现）'),
    'file.save': () => console.info('[功能] 保存配置（待实现）'),
    // 编辑类（先用浏览器原生剪贴板，完整版接业务选区）
    'edit.undo': () => document.execCommand('undo'),
    'edit.redo': () => document.execCommand('redo'),
    'edit.cut': () => document.execCommand('cut'),
    'edit.copy': () => document.execCommand('copy'),
    'edit.paste': () => document.execCommand('paste'),
    // 视图类
    'view.refresh': () => location.reload(),
    // 帮助类：固定联系方式 —— 点击复制客服QQ，并尝试唤起本地QQ临时会话
    // （tencent:// 协议在 Rust 侧 open_external 已放行；唤起失败无系统回调可检测，
    //  由状态栏/支付弹窗常驻的兜底提示「手动搜索QQ号添加客服」覆盖失败场景）
    'help.contact': () => {
      copyText(CONTACT_QQ).then((ok) => {
        ctx.win.setStatus(
          ok ? t('license.copyOk', { qq: CONTACT_QQ }) : t('license.copyFail', { qq: CONTACT_QQ }),
        )
        // 6 秒后恢复配置里的默认跑马灯文案
        window.setTimeout(() => ctx.win.setStatus(appConfig.statusText), 6000)
      })
      openExternal(QQ_CHAT_URL).catch(() => {})
    },
    // 支付入口（菜单「解锁 B → 功能解锁」即触发）
    'pay.open': () => ctx.openPay(),
  }
}

/**
 * 增量菜单：完整版按需追加，不必重写整份 menus。
 * 例：要加一个「工具(T)」菜单：
 *   { id: 'menu-tools', label: '工具', accel: 'T', items: [
 *     { id: 'app.calc', label: '计算器', shortcut: 'Ctrl+1' },
 *   ] }
 * id 重复时框架会告警并忽略，不会静默覆盖。
 */
export const extraMenus: MenuDef[] = [
  {
    // 「解锁」直发命令按钮：items 为空 → 点击不展开下拉，直接执行 pay.open 弹支付窗
    // （中文走 V免签收银台，英文走离线激活码弹窗，路由见 App.vue 的 openPay）
    id: 'pay.open',
    labelKey: 'menu.unlock',
    accel: 'B',
    shortcut: 'Ctrl+U',
    items: [],
  },
]
