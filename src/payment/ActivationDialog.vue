<script setup lang="ts">
/* =============================================================================
 * ActivationDialog.vue —— 英文支付/激活弹窗（离线激活码 · 固定价）
 *
 * 用途：界面语言为 en-US 时的唯一支付弹窗（zh-CN 仍走 PayDialog 的 V免签收银台）。
 * 弹窗内全部文案为英文（词条 activation.*，两种语言各一份，i18n 规范不违反）。
 *
 * 布局与 PayDialog 保持一致：标题 → 激活码输入框 → 确认按钮 → 在线购买按钮 → 取消。
 *
 * 关键行为（逻辑固定，派生项目零改动复用）：
 *   - 验证全部在 Rust 侧（activation_verify，规范见 yingwenzhifutanchaungduijie.txt）
 *   - 激活码 18 位、自生成起 24 小时内首激有效；激活成功后永久有效
 *   - 成功 → emit('success', code)，宿主统一 licenseSave 落盘（与 V免签 共用同一授权，
 *     任一方激活即全局解锁，无需二次付费）
 *   - 「Buy Activation Code」跳转固定价购买页（Google Apps Script 发码）
 * ========================================================================== */
import { computed, ref, watch } from 'vue'
import { activationVerify, openExternal } from '../tauri'
import { t } from '../i18n'

/** 固定价激活码在线购买页（Google Apps Script 发码接口，全项目通用，不要改） */
// 注意：<script setup> 内禁止 ES module export（Vue 3.3+ 编译报错），故此处仅用 const。
const ACTIVATION_PURCHASE_URL =
  'https://script.google.com/macros/s/AKfycbz6t3u60P25pyiSbycRp9hLXprXqYum81CyyRgawQk-kdZVg_khDi1tDOmPFYB4ya7i/exec'

const props = withDefaults(
  defineProps<{
    /** v-model:open */
    open: boolean
    /** 软件名，标题显示为「Activate {appName}」 */
    appName?: string
    /** 在线购买页地址；默认固定发码接口，无需传 */
    purchaseUrl?: string
  }>(),
  {
    appName: '',
    purchaseUrl: ACTIVATION_PURCHASE_URL,
  },
)

const emit = defineEmits<{
  (e: 'update:open', v: boolean): void
  (e: 'success', code: string): void
  (e: 'cancel'): void
}>()

// ── 状态机：input 待输入 / verifying 验证中 / success 成功 / error 失败 ──
type Phase = 'input' | 'verifying' | 'success' | 'error'
const phase = ref<Phase>('input')
const code = ref('')
const errorKind = ref('')

const titleText = computed(() => t('activation.title', { name: props.appName || t('pay.appName') }))
const statusText = computed(() => {
  switch (phase.value) {
    case 'verifying': return t('activation.verifying')
    case 'success': return t('activation.success')
    case 'error': return errorKind.value ? t(`activation.${errorKind.value}`) : ''
    default: return ''
  }
})

function closeDialog(byUser: boolean) {
  if (phase.value === 'verifying') return
  if (byUser) emit('cancel')
  emit('update:open', false)
}

async function confirmActivation() {
  const value = code.value.trim()
  if (!value || phase.value === 'verifying' || phase.value === 'success') return
  phase.value = 'verifying'
  errorKind.value = ''
  try {
    const status = await activationVerify(value)
    if (status === 'valid') {
      phase.value = 'success'
      emit('success', value.toUpperCase())
      setTimeout(() => closeDialog(false), 1500)
    } else {
      phase.value = 'error'
      // invalid_format / invalid_charset / invalid_signature 统一按「无效」提示
      errorKind.value =
        status === 'expired' ? 'expired'
        : status === 'invalid_future_code' ? 'future'
        : 'invalid'
    }
  } catch {
    phase.value = 'error'
    errorKind.value = 'unavailable'
  }
}

function buyOnline() {
  void openExternal(props.purchaseUrl)
}

watch(
  () => props.open,
  (v) => {
    if (v) {
      phase.value = 'input'
      code.value = ''
      errorKind.value = ''
    }
  },
  { immediate: true },
)
</script>

<template>
  <div
    v-show="open"
    class="fixed inset-0 bg-slate-900/50 backdrop-blur-sm z-[70] flex items-center justify-center p-4"
    @click.self="closeDialog(true)"
  >
    <div class="w-full max-w-sm bg-white dark:bg-zinc-800 border border-slate-200 dark:border-zinc-700 rounded-xl shadow-2xl p-6 select-none">
      <!-- 标题 -->
      <h3 class="text-center text-base font-semibold text-slate-900 dark:text-white">{{ titleText }}</h3>
      <p class="mt-2 text-center text-[11px] leading-relaxed text-slate-500 dark:text-zinc-400">
        {{ t('activation.desc') }}
      </p>

      <!-- 激活码输入框 -->
      <div class="mt-5">
        <label class="block text-[11px] font-medium text-slate-500 dark:text-zinc-400 mb-1.5">
          {{ t('activation.codeLabel') }}
        </label>
        <input
          v-model="code"
          type="text"
          maxlength="18"
          spellcheck="false"
          autocomplete="off"
          class="w-full h-11 px-3 rounded-lg border border-slate-200 dark:border-zinc-600 bg-white dark:bg-zinc-900
                 text-center text-base font-mono tracking-[0.2em] uppercase text-slate-800 dark:text-zinc-100
                 focus:outline-none focus:border-blue-500 focus:ring-1 focus:ring-blue-500 transition-colors"
          :class="phase === 'error' ? 'border-red-400 dark:border-red-500' : ''"
          :placeholder="t('activation.codePlaceholder')"
          :disabled="phase === 'verifying' || phase === 'success'"
          @keyup.enter="confirmActivation"
        >
      </div>

      <!-- 状态提示 -->
      <div
        v-if="statusText"
        class="mt-2.5 text-center text-[11px] font-medium"
        :class="phase === 'success'
          ? 'text-green-600 dark:text-green-400'
          : phase === 'error'
            ? 'text-red-500'
            : 'text-slate-500 dark:text-zinc-400'"
      >
        {{ statusText }}
      </div>

      <!-- 确认激活 -->
      <button
        class="mt-5 w-full py-2.5 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium transition-colors
               disabled:opacity-50 disabled:pointer-events-none"
        :disabled="!code.trim() || phase === 'verifying' || phase === 'success'"
        @click="confirmActivation"
      >
        <i v-if="phase === 'verifying'" class="fa-solid fa-circle-notch fa-spin mr-1.5" />
        <i v-else-if="phase === 'success'" class="fa-solid fa-check mr-1.5" />
        {{ t('activation.confirm') }}
      </button>

      <!-- 在线购买激活码（固定价，Google Apps Script 发码页） -->
      <button
        class="mt-2.5 w-full py-2.5 rounded-lg border border-blue-600 text-blue-600 dark:text-blue-400 dark:border-blue-400
               hover:bg-blue-50 dark:hover:bg-blue-900/20 text-sm font-medium transition-colors inline-flex items-center justify-center gap-2"
        @click="buyOnline"
      >
        <i class="fa-solid fa-cart-shopping" />
        {{ t('activation.buy') }}
      </button>

      <!-- 取消 -->
      <button
        class="mt-2.5 w-full py-2 rounded-lg bg-slate-100 dark:bg-zinc-700 hover:bg-slate-200 dark:hover:bg-zinc-600
               text-slate-700 dark:text-zinc-200 text-sm font-medium transition-colors"
        @click="closeDialog(true)"
      >
        {{ t('activation.cancel') }}
      </button>
    </div>
  </div>
</template>
