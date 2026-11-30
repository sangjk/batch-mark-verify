<script setup lang="ts">
/* =============================================================================
 * QqSupport.vue —— QQ 在线客服（可复用组件，两种形态）
 *
 *   mode="inline"  内联形态：一行「在线客服 QQ」按钮 + 兜底提示，用于支付弹窗底部
 *   mode="card"    悬浮形态：极小的 QQ 图标，点击弹出客服卡片，用于主窗口状态栏
 *
 * 行为（对应在线客服规则）：
 *   - 点击「打开QQ聊天」→ 通过 tencent://message/?uin=xxx 唤起本地 QQ 客户端临时会话
 *   - 无法可靠检测唤起是否成功（系统层面无回调），因此始终展示兜底提示：
 *     「若未自动打开聊天窗口，请手动搜索QQ号 xxx 添加客服」+ 一键复制
 * ========================================================================== */
import { ref } from 'vue'
import { t } from '../i18n'
import { openExternal } from '../tauri'
import { copyText } from '../config/app.commands'
import { CONTACT_QQ, QQ_CHAT_URL } from '../config/app.config'

withDefaults(defineProps<{ mode?: 'inline' | 'card' }>(), { mode: 'inline' })

/** 悬浮卡片开关（仅 card 模式使用） */
const showCard = ref(false)
/** 复制成功反馈（1.5 秒后还原） */
const copied = ref(false)

/** 唤起本地 QQ 临时会话；失败不抛错（兜底提示常驻，覆盖失败场景） */
function openQqChat() {
  openExternal(QQ_CHAT_URL).catch(() => {})
}

/** 复制客服 QQ 号 */
async function copyQq() {
  copied.value = await copyText(CONTACT_QQ)
  window.setTimeout(() => { copied.value = false }, 1500)
}
</script>

<template>
  <!-- ═══ 内联形态：支付弹窗底部 ═══ -->
  <div v-if="mode === 'inline'" class="mt-3 text-center select-none">
    <button
      type="button"
      class="inline-flex items-center gap-1.5 text-[11px] font-medium text-slate-500 dark:text-zinc-400
             hover:text-sky-600 dark:hover:text-sky-400 transition-colors"
      @click="openQqChat"
    >
      <i class="fa-brands fa-qq text-sky-500 text-xs" aria-hidden="true" />
      <span>{{ t('qq.numberLabel') }}：<span class="font-semibold tabular-nums">{{ CONTACT_QQ }}</span>（{{ t('qq.open') }}）</span>
    </button>
    <div class="mt-1 text-[10px] leading-relaxed text-slate-400 dark:text-zinc-500">
      {{ t('qq.fallback', { qq: CONTACT_QQ }) }}
      <button
        type="button"
        class="text-sky-500 hover:text-sky-600 hover:underline font-medium"
        @click="copyQq"
      >{{ copied ? t('qq.copied') : t('qq.copy') }}</button>
    </div>
  </div>

  <!-- ═══ 悬浮形态：状态栏极小图标 + 弹出卡片 ═══ -->
  <div v-else class="relative select-none">
    <!-- 极小客服图标（融入状态栏，不喧宾夺主） -->
    <button
      type="button"
      class="w-5 h-5 inline-flex items-center justify-center rounded text-slate-400 dark:text-zinc-500
             hover:text-sky-500 dark:hover:text-sky-400 hover:bg-sky-50 dark:hover:bg-zinc-700 transition-colors"
      :title="t('qq.title')"
      :aria-label="t('qq.title')"
      @click="showCard = !showCard"
    >
      <i class="fa-brands fa-qq text-[11px]" aria-hidden="true" />
    </button>

    <!-- 点击空白处关闭 -->
    <div v-if="showCard" class="fixed inset-0 z-[75]" @click="showCard = false" />

    <!-- 客服卡片：向上弹出（状态栏在窗口最底部） -->
    <div
      v-if="showCard"
      class="absolute bottom-7 right-0 z-[80] w-60 bg-white dark:bg-zinc-800 border border-slate-200 dark:border-zinc-700
             rounded-xl shadow-xl overflow-hidden"
    >
      <!-- 卡片头 -->
      <div class="px-3 py-2.5 bg-gradient-to-r from-sky-50 to-white dark:from-zinc-700/60 dark:to-zinc-800 border-b border-slate-100 dark:border-zinc-700">
        <div class="flex items-center gap-1.5">
          <i class="fa-brands fa-qq text-sky-500" aria-hidden="true" />
          <span class="text-xs font-semibold text-slate-800 dark:text-zinc-100">{{ t('qq.title') }}</span>
          <span class="ml-auto inline-flex items-center gap-1 text-[10px] text-slate-400 dark:text-zinc-500">
            <span class="w-1.5 h-1.5 rounded-full bg-green-500" aria-hidden="true" />
            {{ t('qq.status') }}
          </span>
        </div>
      </div>
      <!-- 卡片体 -->
      <div class="p-3">
        <div class="flex justify-between items-center text-[11px] mb-2.5">
          <span class="text-slate-400 dark:text-zinc-500">{{ t('qq.numberLabel') }}</span>
          <span class="font-semibold text-slate-700 dark:text-zinc-200 tabular-nums">{{ CONTACT_QQ }}</span>
        </div>
        <button
          type="button"
          class="w-full h-8 rounded-lg bg-sky-500 hover:bg-sky-600 text-white text-xs font-semibold
                 inline-flex items-center justify-center gap-1.5 transition-colors"
          @click="openQqChat"
        >
          <i class="fa-brands fa-qq" aria-hidden="true" />
          {{ t('qq.open') }}
        </button>
        <div class="mt-2 text-[10px] leading-relaxed text-slate-400 dark:text-zinc-500 text-center">
          {{ t('qq.fallback', { qq: CONTACT_QQ }) }}
          <button
            type="button"
            class="text-sky-500 hover:text-sky-600 hover:underline font-medium"
            @click="copyQq"
          >{{ copied ? t('qq.copied') : t('qq.copy') }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
