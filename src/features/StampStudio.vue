<script setup lang="ts">
/**
 * StampStudio.vue —— 一键批量印记客户区（完整业务功能）
 * 拖入图片/文件夹 → 设置印记内容与样式 → 实时预览 → 批量导出到新文件。
 * 原图全程只读，绝不覆盖；导出需已解锁（功能限制支付）。
 */
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { t } from '../i18n'
import {
  readImage,
  saveImage,
  scanImages,
  onFileDrop,
  type ImageFileInfo,
} from '../tauri'
import {
  DEFAULT_CONTENT,
  DEFAULT_STYLE,
  buildStampText,
  canvasToDataUrl,
  drawStamp,
  formatSeq,
  loadImage,
  parseTemplate,
  previewSeqs,
  resolveOutputFormat,
  safeDimensions,
  type StampContent,
  type StampStyle,
} from './stamp'

const props = defineProps<{ unlocked: boolean }>()
const emit = defineEmits<{ (e: 'request-pay'): void }>()

// ── 状态 ─────────────────────────────────────────────────────────────────
const files = ref<ImageFileInfo[]>([])
const selectedIndex = ref(0)
const recursive = ref(false)
const content = reactive<StampContent>({ ...DEFAULT_CONTENT, customValues: [] })
const style = reactive<StampStyle>({ ...DEFAULT_STYLE })
const unifyFormat = ref<'keep' | 'jpg' | 'png' | 'webp'>('keep')
const quality = ref(95)
const outDir = ref('') // 空 = 同目录输出
const csvText = ref('')

const busy = ref(false)
const progress = ref({ done: 0, total: 0, current: '' })
const failures = ref<{ name: string; reason: string }[]>([])
const lastResult = ref('')
const previewError = ref('')

const previewCanvas = ref<HTMLCanvasElement | null>(null)
let unlistenDrop: (() => void) | null = null
let previewToken = 0

// ── 占位符校验 ───────────────────────────────────────────────────────────
const parsed = computed(() => parseTemplate(content.template))
const unknownTokens = computed(() => parsed.value.unknown)
const seqPreviews = computed(() => previewSeqs(content, 5))

watch(csvText, (v) => {
  content.customValues = v.split(/\r?\n/).map((s) => s.trim()).filter(Boolean)
})

// ── 拖放 / 选择 ──────────────────────────────────────────────────────────
async function addPaths(paths: string[]) {
  if (!paths.length) return
  try {
    const found = await scanImages(paths, recursive.value)
    if (!found.length) {
      lastResult.value = t('stamp.noImages')
      return
    }
    const existing = new Set(files.value.map((f) => f.path))
    for (const f of found) if (!existing.has(f.path)) files.value.push(f)
    lastResult.value = t('stamp.added', { n: String(found.length) })
    if (selectedIndex.value >= files.value.length) selectedIndex.value = 0
    void renderPreview()
  } catch (e) {
    lastResult.value = `${t('stamp.scanFail')}: ${String(e)}`
  }
}

function onDropBrowser(e: DragEvent) {
  e.preventDefault()
  // 浏览器环境仅能拿到 File 名，无本地绝对路径；Tauri 环境走原生拖放事件。
  lastResult.value = t('stamp.dropBrowserHint')
}

async function clearFiles() {
  files.value = []
  selectedIndex.value = 0
  failures.value = []
  lastResult.value = ''
  previewError.value = ''
  const c = previewCanvas.value
  if (c) {
    const ctx = c.getContext('2d')
    ctx?.clearRect(0, 0, c.width, c.height)
  }
}

function moveFile(index: number, dir: -1 | 1) {
  const to = index + dir
  if (to < 0 || to >= files.value.length) return
  const arr = files.value.slice()
  const [item] = arr.splice(index, 1)
  arr.splice(to, 0, item)
  files.value = arr
  selectedIndex.value = to
  void renderPreview()
}

// ── 预览：读取选中图片 → 绘制 → 显示 ──────────────────────────────────────
async function renderPreview() {
  const token = ++previewToken
  const canvas = previewCanvas.value
  const f = files.value[selectedIndex.value]
  if (!canvas || !f) return
  previewError.value = ''
  try {
    const dataUrl = await readImage(f.path)
    if (token !== previewToken) return
    const img = await loadImage(dataUrl)
    if (token !== previewToken) return
    const dim = safeDimensions(img.naturalWidth, img.naturalHeight)
    canvas.width = dim.w
    canvas.height = dim.h
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    ctx.clearRect(0, 0, dim.w, dim.h)
    ctx.drawImage(img, 0, 0, dim.w, dim.h)
    drawStamp(canvas, stampTextFor(f, selectedIndex.value), style)
  } catch (e) {
    previewError.value = `${t('stamp.previewFail')}: ${String(e)}`
  }
}

function stampTextFor(f: ImageFileInfo, index: number): string {
  const seq = content.seqStart + index * content.seqStep
  return buildStampText(
    content.template,
    {
      fileName: f.name.replace(/\.[^.]+$/, ''),
      seq,
      seqDigits: content.seqDigits,
      seqOverflow: false,
      date: Date.now(),
      modified: f.modified * 1000,
      customValue: content.customValues[index] ?? '',
    },
    content.dateFormat,
  )
}

watch([content, style, selectedIndex], () => void renderPreview(), { deep: true })

// ── 批量导出 ─────────────────────────────────────────────────────────────
async function startBatch() {
  if (busy.value) return
  if (!files.value.length) {
    lastResult.value = t('stamp.noImages')
    return
  }
  if (unknownTokens.value.length) {
    lastResult.value = `${t('stamp.unknownToken')}: ${unknownTokens.value.join(', ')}`
    return
  }
  if (!props.unlocked) {
    emit('request-pay')
    return
  }

  busy.value = true
  failures.value = []
  lastResult.value = ''
  progress.value = { done: 0, total: files.value.length, current: '' }
  let ok = 0
  const scratch = document.createElement('canvas')

  try {
    for (let i = 0; i < files.value.length; i++) {
      const f = files.value[i]
      progress.value.current = f.name
      try {
        const dataUrl = await readImage(f.path)
        const img = await loadImage(dataUrl)
        const dim = safeDimensions(img.naturalWidth, img.naturalHeight)
        scratch.width = dim.w
        scratch.height = dim.h
        const ctx = scratch.getContext('2d')
        if (!ctx) throw new Error('no 2d context')
        ctx.clearRect(0, 0, dim.w, dim.h)
        ctx.drawImage(img, 0, 0, dim.w, dim.h)
        drawStamp(scratch, stampTextFor(f, i), style)

        const fmt = resolveOutputFormat(f.ext, unifyFormat.value)
        const encoded = canvasToDataUrl(scratch, fmt, quality.value)
        const dir = outDir.value.trim() || outDirFor(f.path)
        const baseName = f.name.replace(/\.[^.]+$/, '')
        await saveImage({
          outDir: dir,
          baseName,
          ext: fmt,
          dataUrl: encoded,
        })
        ok++
      } catch (e) {
        failures.value.push({ name: f.name, reason: String(e) })
      } finally {
        progress.value.done = i + 1
        // 释放大画布引用，控制内存峰值
        scratch.width = 1
        scratch.height = 1
      }
    }
    lastResult.value = t('stamp.batchDone', {
      ok: String(ok),
      fail: String(failures.value.length),
    })
  } finally {
    busy.value = false
    progress.value.current = ''
  }
}

// 计算输出目录的辅助（避免正则嵌套歧义，单独成函数更稳）
function outDirFor(path: string): string {
  const sep = path.includes('\\') ? '\\' : '/'
  const i = path.lastIndexOf(sep)
  return i > 0 ? path.slice(0, i) : '.'
}

onMounted(async () => {
  try {
    unlistenDrop = await onFileDrop((paths) => void addPaths(paths))
  } catch {
    /* 非 Tauri 环境：无原生拖放，浏览器拖放仅提示 */
  }
  // CI 截图专用钩子：?promo=1 时暴露，供截图脚本注入真实图片素材。
  // 仅在显式 URL 参数下启用，正常用户运行不会有此全局函数。
  if (typeof window !== 'undefined' && new URLSearchParams(window.location.search).has('promo')) {
    ;(window as unknown as Record<string, unknown>).__promoAddFiles = (paths: string[]) => void addPaths(paths)
  }
})

onBeforeUnmount(() => {
  unlistenDrop?.()
})

const seqDigitsOptions = [3, 4, 5, 6, 2, 1]
const positions = ['tl', 'tc', 'tr', 'ml', 'mc', 'mr', 'bl', 'bc', 'br'] as const
const fontOptions = [
  { label: 'Microsoft YaHei', value: 'Microsoft YaHei, SimHei, sans-serif' },
  { label: 'SimSun', value: 'SimSun, Songti SC, serif' },
  { label: 'Arial', value: 'Arial, Helvetica, sans-serif' },
  { label: 'Times New Roman', value: '"Times New Roman", serif' },
]
const dateFormats = ['YYYYMMDD', 'YYYY-MM-DD', 'YYYY-MM-DD HH:mm', 'YYYYMMDDHHmmss', 'HH:mm:ss']
</script>

<template>
  <section class="stamp-studio h-full w-full flex flex-col gap-2 text-[13px] text-slate-700 dark:text-slate-200 min-h-0">
    <!-- 顶部：拖放区 + 文件列表 -->
    <div class="flex gap-2 min-h-0" style="height: 42%">
      <!-- 拖放区 -->
      <div
        class="w-[38%] shrink-0 border-2 border-dashed border-slate-300 dark:border-slate-600 rounded flex flex-col items-center justify-center text-center px-3 cursor-default select-none"
        @dragover.prevent
        @drop="onDropBrowser"
      >
        <i class="fa-solid fa-images text-3xl text-slate-400 mb-2" />
        <div class="font-medium">{{ t('stamp.dropTitle') }}</div>
        <div class="text-[11px] text-slate-400 mt-1 leading-relaxed">{{ t('stamp.dropHint') }}</div>
        <div class="flex gap-2 mt-3">
          <button class="px-2 py-1 rounded border border-slate-300 dark:border-slate-600 hover:bg-slate-100 dark:hover:bg-slate-700" @click="lastResult = t('stamp.dropHint')">
            {{ t('stamp.addFiles') }}
          </button>
          <button class="px-2 py-1 rounded border border-slate-300 dark:border-slate-600 hover:bg-slate-100 dark:hover:bg-slate-700" @click="clearFiles">
            {{ t('stamp.clear') }}
          </button>
        </div>
        <label class="flex items-center gap-1 mt-2 text-[11px]">
          <input v-model="recursive" type="checkbox" />
          {{ t('stamp.recursive') }}
        </label>
      </div>

      <!-- 文件列表 -->
      <div class="flex-1 border border-slate-200 dark:border-slate-700 rounded flex flex-col min-h-0 overflow-hidden">
        <div class="px-2 py-1 bg-slate-50 dark:bg-slate-800 border-b border-slate-200 dark:border-slate-700 flex items-center justify-between">
          <span class="font-medium">{{ t('stamp.fileList') }}（{{ files.length }}）</span>
          <span class="text-[11px] text-slate-400">{{ t('stamp.seqPreview') }}: {{ seqPreviews.join(', ') }}</span>
        </div>
        <div class="flex-1 overflow-y-auto min-h-0">
          <div
            v-for="(f, i) in files"
            :key="f.path"
            class="flex items-center gap-2 px-2 py-1 cursor-pointer border-b border-slate-100 dark:border-slate-800"
            :class="i === selectedIndex ? 'bg-blue-50 dark:bg-blue-900/30' : 'hover:bg-slate-50 dark:hover:bg-slate-800'"
            @click="selectedIndex = i"
          >
            <span class="w-9 text-right text-slate-400">{{ formatSeq(content.seqStart + i * content.seqStep, content.seqDigits).text }}</span>
            <span class="flex-1 truncate" :title="f.path">{{ f.name }}</span>
            <span class="text-[11px] text-slate-400">{{ (f.size / 1024 / 1024).toFixed(1) }} MB</span>
            <button class="px-1 text-slate-400 hover:text-slate-700" title="↑" @click.stop="moveFile(i, -1)">↑</button>
            <button class="px-1 text-slate-400 hover:text-slate-700" title="↓" @click.stop="moveFile(i, 1)">↓</button>
          </div>
          <div v-if="!files.length" class="p-4 text-center text-slate-400">{{ t('stamp.emptyList') }}</div>
        </div>
      </div>
    </div>

    <!-- 中部：参数面板 + 预览 -->
    <div class="flex gap-2 min-h-0 flex-1">
      <!-- 参数 -->
      <div class="w-[46%] shrink-0 border border-slate-200 dark:border-slate-700 rounded overflow-y-auto px-3 py-2 space-y-3">
        <!-- 内容 -->
        <fieldset class="space-y-1.5">
          <legend class="font-medium">{{ t('stamp.contentTitle') }}</legend>
          <label class="block">
            <span class="text-[11px] text-slate-500">{{ t('stamp.template') }}</span>
            <input v-model="content.template" type="text" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent" />
          </label>
          <div v-if="unknownTokens.length" class="text-[11px] text-red-600 dark:text-red-400">
            {{ t('stamp.unknownToken') }}: {{ unknownTokens.join(', ') }}
          </div>
          <div class="text-[11px] text-slate-400">{{ t('stamp.templateHint') }}</div>
          <div class="grid grid-cols-3 gap-2">
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.seqStart') }}</span>
              <input v-model.number="content.seqStart" type="number" min="0" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent" /></label>
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.seqDigits') }}</span>
              <select v-model.number="content.seqDigits" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent">
                <option v-for="d in seqDigitsOptions" :key="d" :value="d">{{ d }}</option>
              </select></label>
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.seqStep') }}</span>
              <input v-model.number="content.seqStep" type="number" min="1" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent" /></label>
          </div>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.dateFormat') }}</span>
            <select v-model="content.dateFormat" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent">
              <option v-for="f in dateFormats" :key="f" :value="f">{{ f }}</option>
            </select></label>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.csvHint') }}</span>
            <textarea v-model="csvText" rows="2" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent text-[11px]" :placeholder="t('stamp.csvPlaceholder')" /></label>
        </fieldset>

        <!-- 样式 -->
        <fieldset class="space-y-1.5">
          <legend class="font-medium">{{ t('stamp.styleTitle') }}</legend>
          <div class="grid grid-cols-2 gap-2">
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.font') }}</span>
              <select v-model="style.fontFamily" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent">
                <option v-for="o in fontOptions" :key="o.value" :value="o.value">{{ o.label }}</option>
              </select></label>
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.color') }}</span>
              <input v-model="style.color" type="color" class="w-full h-8 border border-slate-300 dark:border-slate-600 rounded bg-transparent" /></label>
          </div>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.fontSize') }}（{{ style.fontSizePct }}%）</span>
            <input v-model.number="style.fontSizePct" type="range" min="1" max="20" step="0.5" class="w-full" /></label>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.opacity') }}（{{ style.opacity }}%）</span>
            <input v-model.number="style.opacity" type="range" min="0" max="100" class="w-full" /></label>
          <div class="grid grid-cols-2 gap-2">
            <label class="flex items-center gap-1"><input v-model="style.stroke" type="checkbox" />{{ t('stamp.stroke') }}</label>
            <label v-if="style.stroke" class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.strokeColor') }}</span>
              <input v-model="style.strokeColor" type="color" class="w-full h-8 border border-slate-300 dark:border-slate-600 rounded bg-transparent" /></label>
            <label class="flex items-center gap-1"><input v-model="style.shadow" type="checkbox" />{{ t('stamp.shadow') }}</label>
            <label v-if="style.shadow" class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.shadowColor') }}</span>
              <input v-model="style.shadowColor" type="color" class="w-full h-8 border border-slate-300 dark:border-slate-600 rounded bg-transparent" /></label>
          </div>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.rotation') }}（{{ style.rotation }}°）</span>
            <input v-model.number="style.rotation" type="range" min="-180" max="180" class="w-full" /></label>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.margin') }}（{{ style.marginPct }}%）</span>
            <input v-model.number="style.marginPct" type="range" min="0" max="15" step="0.5" class="w-full" /></label>
        </fieldset>

        <!-- 位置 -->
        <fieldset class="space-y-1.5">
          <legend class="font-medium">{{ t('stamp.positionTitle') }}</legend>
          <div class="grid grid-cols-3 gap-1 w-[120px]">
            <button
              v-for="p in positions"
              :key="p"
              class="h-7 rounded border text-[10px]"
              :class="!style.tile && style.position === p ? 'bg-blue-500 text-white border-blue-500' : 'border-slate-300 dark:border-slate-600 hover:bg-slate-100 dark:hover:bg-slate-700'"
              @click="style.tile = false; style.position = p"
            >{{ p }}</button>
          </div>
          <label class="flex items-center gap-1"><input v-model="style.tile" type="checkbox" />{{ t('stamp.tile') }}</label>
          <template v-if="style.tile">
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.tileGapX') }}（{{ style.tileGapXPct }}%）</span>
              <input v-model.number="style.tileGapXPct" type="range" min="8" max="60" class="w-full" /></label>
            <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.tileGapY') }}（{{ style.tileGapYPct }}%）</span>
              <input v-model.number="style.tileGapYPct" type="range" min="8" max="60" class="w-full" /></label>
          </template>
        </fieldset>

        <!-- 输出 -->
        <fieldset class="space-y-1.5">
          <legend class="font-medium">{{ t('stamp.outputTitle') }}</legend>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.format') }}</span>
            <select v-model="unifyFormat" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent">
              <option value="keep">{{ t('stamp.keepFormat') }}</option>
              <option value="jpg">JPEG</option>
              <option value="png">PNG</option>
              <option value="webp">WebP</option>
            </select></label>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.quality') }}（{{ quality }}）</span>
            <input v-model.number="quality" type="range" min="50" max="100" class="w-full" /></label>
          <label class="block"><span class="text-[11px] text-slate-500">{{ t('stamp.outDir') }}</span>
            <input v-model="outDir" type="text" class="w-full px-2 py-1 border border-slate-300 dark:border-slate-600 rounded bg-transparent" :placeholder="t('stamp.outDirHint')" /></label>
        </fieldset>
      </div>

      <!-- 预览 -->
      <div class="flex-1 border border-slate-200 dark:border-slate-700 rounded flex flex-col min-h-0 overflow-hidden">
        <div class="px-2 py-1 bg-slate-50 dark:bg-slate-800 border-b border-slate-200 dark:border-slate-700 font-medium">
          {{ t('stamp.previewTitle') }}<span v-if="files[selectedIndex]" class="text-[11px] text-slate-400 ml-2">{{ files[selectedIndex].name }}</span>
        </div>
        <div class="flex-1 min-h-0 overflow-auto flex items-center justify-center bg-slate-100 dark:bg-slate-900 p-2">
          <canvas ref="previewCanvas" class="max-w-full max-h-full shadow" style="image-rendering: auto" />
        </div>
        <div v-if="previewError" class="px-2 text-[11px] text-red-600 dark:text-red-400">{{ previewError }}</div>
      </div>
    </div>

    <!-- 底部：操作栏 + 进度 + 汇总 -->
    <div class="border border-slate-200 dark:border-slate-700 rounded px-3 py-2 space-y-1.5">
      <div class="flex items-center gap-2">
        <button
          class="px-3 py-1.5 rounded text-white"
          :class="busy ? 'bg-slate-400' : 'bg-blue-600 hover:bg-blue-700'"
          :disabled="busy"
          @click="startBatch"
        >
          <i class="fa-solid fa-stamp mr-1" />{{ t('stamp.start') }}
        </button>
        <span v-if="!unlocked" class="text-[11px] text-amber-600 dark:text-amber-400">{{ t('stamp.needUnlock') }}</span>
        <span v-if="busy" class="text-[11px] text-slate-500">{{ t('stamp.processing') }} {{ progress.done }}/{{ progress.total }} — {{ progress.current }}</span>
        <span v-else-if="lastResult" class="text-[11px] text-slate-500">{{ lastResult }}</span>
      </div>
      <div v-if="busy" class="w-full h-1.5 bg-slate-200 dark:bg-slate-700 rounded overflow-hidden">
        <div class="h-full bg-blue-600 transition-all" :style="{ width: `${progress.total ? progress.done / progress.total * 100 : 0}%` }" />
      </div>
      <div v-if="failures.length" class="text-[11px] text-red-600 dark:text-red-400 max-h-16 overflow-y-auto">
        <div v-for="(f, i) in failures" :key="i">{{ f.name }}: {{ f.reason }}</div>
      </div>
    </div>
  </section>
</template>
