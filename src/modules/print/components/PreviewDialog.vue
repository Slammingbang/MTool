<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { invoke } from "@tauri-apps/api/core";
import { Document, MagicStick, Picture, Refresh, ZoomIn, ZoomOut } from "@element-plus/icons-vue";
import { previewFile, renameApply, renameCheck, renameSuggest, type PreviewData } from "../api";

const props = withDefaults(
  defineProps<{
    modelValue: boolean;
    path: string;
    /** 是否允许在预览里直接改名（主列表打开时开启；智能改名里的预览不需要）。 */
    allowRename?: boolean;
  }>(),
  { allowRename: false },
);

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
  renamed: [oldPath: string, newPath: string];
}>();

const loading = ref(false);
const error = ref("");
const data = ref<PreviewData | null>(null);
const zoom = ref(1);
const canvasRef = ref<HTMLElement | null>(null);
const dragging = ref(false);
let dragStartX = 0;
let dragStartY = 0;
let dragScrollLeft = 0;
let dragScrollTop = 0;
// 改名成功后父组件会把路径换成新路径；这里记下来，跳过随之而来的那次重载，避免预览闪一下。
let pendingPathAfterRename = "";

const renameLoading = ref(false);
const renameApplying = ref(false);
const renameValue = ref("");
const renameHint = ref("");
const renameGroup = ref<string[]>([]);

const title = computed(() => {
  if (props.allowRename) return "预览与改名";
  return data.value?.name || "文件预览";
});

function errorText(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.message;
  return String(value ?? "未知错误");
}

function basename(path: string): string {
  return path.replace(/^.*[\\/]/, "");
}

function dirname(path: string): string {
  const match = path.match(/^(.*)[\\/][^\\/]*$/);
  return match ? match[1] : "";
}

function stemOf(name: string): string {
  return name.replace(/\.(pdf|xml|ofd|jpg|jpeg|png)$/i, "");
}

function extOf(path: string): string {
  const match = path.match(/\.([a-z0-9]+)$/i);
  return match ? match[1].toLowerCase() : "";
}

function splitName(name: string): { stem: string; ext: string } {
  const match = name.match(/^(.*)\.([A-Za-z0-9]+)$/);
  return match ? { stem: match[1], ext: match[2] } : { stem: name, ext: "" };
}

function amountOfName(name: string): string {
  const { stem } = splitName(name);
  const match = stem.match(/_(\d+(?:\.\d{1,2})?)$/);
  return match ? match[1] : "";
}

function withAmount(name: string, amount: string): string {
  const { stem, ext } = splitName(name);
  const suffix = ext ? `.${ext}` : "";
  const cleaned = stem.replace(/_\d+(?:\.\d{1,2})?$/, "");
  return amount ? `${cleaned}_${amount}${suffix}` : `${cleaned}${suffix}`;
}

const renameStem = computed(() => splitName(renameValue.value).stem);
const renameAmount = computed(() => amountOfName(renameValue.value));

function onStemInput(value: string) {
  const ext = extOf(props.path);
  renameValue.value = ext ? `${value}.${ext}` : value;
}

function onAmountInput(value: string) {
  renameValue.value = withAmount(renameValue.value, value.trim());
}


function zoomIn() {
  zoom.value = Math.min(3, Number((zoom.value + 0.25).toFixed(2)));
}

function zoomOut() {
  zoom.value = Math.max(0.5, Number((zoom.value - 0.25).toFixed(2)));
}

function onWheel(event: WheelEvent) {
  if (!data.value?.dataUrl) return;
  if (event.deltaY < 0) zoomIn();
  else zoomOut();
}

function startDrag(event: MouseEvent) {
  const canvas = canvasRef.value;
  if (!canvas || !data.value?.dataUrl) return;
  dragging.value = true;
  dragStartX = event.clientX;
  dragStartY = event.clientY;
  dragScrollLeft = canvas.scrollLeft;
  dragScrollTop = canvas.scrollTop;
}

function onDrag(event: MouseEvent) {
  if (!dragging.value) return;
  const canvas = canvasRef.value;
  if (!canvas) return;
  canvas.scrollLeft = dragScrollLeft - (event.clientX - dragStartX);
  canvas.scrollTop = dragScrollTop - (event.clientY - dragStartY);
}

function endDrag() {
  dragging.value = false;
}

async function openExternal() {
  if (!props.path) return;
  try {
    await invoke("app_open_file", { path: props.path });
  } catch (value) {
    ElMessage.error(`外部打开失败：${errorText(value)}`);
  }
}

/** 智能识别：只解析当前文件 + 同目录 XML 匹配发票号，算出建议文件名（不改动文件）。 */
async function smartRecognize() {
  if (!props.path) return;
  renameLoading.value = true;
  renameHint.value = "";
  renameGroup.value = [props.path];
  try {
    const suggestion = await renameSuggest(props.path);
    if (suggestion.group.length) renameGroup.value = suggestion.group;
    if (!suggestion.newName.trim()) {
      renameValue.value = data.value?.name || basename(props.path);
      const message = suggestion.detail || "未识别出对应规则的文件，请手动改名，或联系作者添加识别模板。";
      renameHint.value = message;
      ElMessage.warning(message);
      return;
    }
    renameValue.value = suggestion.newName.trim();
    if (renameGroup.value.length > 1) {
      const names = renameGroup.value.map((path) => basename(path)).join("、");
      renameHint.value = `同一张发票的 PDF/OFD/XML 必须同名（发票号相同），保存时这 ${renameGroup.value.length} 个文件会一起改名：${names}`;
    } else if (suggestion.status === "same") {
      renameHint.value = "当前名称已符合规范";
    } else if (suggestion.status === "duplicate") {
      renameHint.value = suggestion.detail || "与其他文件内容重复";
    } else if (suggestion.detail && suggestion.detail !== suggestion.kind) {
      renameHint.value = suggestion.detail;
    }
  } catch (value) {
    ElMessage.error(`智能识别失败：${errorText(value)}`);
  } finally {
    renameLoading.value = false;
  }
}

async function applyRename() {
  const input = renameValue.value.trim();
  if (!input) {
    ElMessage.warning("请输入文件名");
    return;
  }
  if (!props.allowRename) return;
  const newStem = stemOf(input) || input;
  const targets = (renameGroup.value.length ? renameGroup.value : [props.path]).map((path) => {
    const ext = extOf(path);
    return { oldPath: path, newName: ext ? `${newStem}.${ext}` : newStem };
  });
  const currentName = basename(props.path);
  if (targets.length === 1 && targets[0].newName === currentName) {
    ElMessage.info("文件名没有变化");
    return;
  }
  // 保存前查重：目录里已有同名文件就先提醒，不直接改。
  try {
    const conflicts = await renameCheck(
      dirname(props.path),
      targets.map((item) => item.oldPath),
      targets.map((item) => item.newName),
    );
    if (conflicts.length) {
      ElMessage.warning(`文件名已存在，请换一个名字：${conflicts.join("、")}`);
      return;
    }
  } catch {
    // 查重失败不阻塞；后端 rename_apply 仍会拒绝覆盖已有文件。
  }
  renameApplying.value = true;
  try {
    const result = await renameApply(targets);
    if (result.failed.length) {
      ElMessage.error(`改名失败：${result.failed[0].reason || "未知原因"}`);
      return;
    }
    const ext = extOf(props.path);
    const nextName = ext ? `${newStem}.${ext}` : newStem;
    const newPath = `${dirname(props.path)}\\${nextName}`;
    if (data.value) data.value.name = nextName;
    renameValue.value = nextName;
    renameHint.value = "";
    renameGroup.value = [newPath];
    pendingPathAfterRename = newPath;
    ElMessage.success(targets.length > 1 ? `已改名 ${result.ok.length} 个文件` : "已改名");
    emit("renamed", props.path, newPath);
  } catch (value) {
    ElMessage.error(`改名失败：${errorText(value)}`);
  } finally {
    renameApplying.value = false;
  }
}

async function load() {
  if (!props.path) return;
  loading.value = true;
  error.value = "";
  data.value = null;
  zoom.value = 1;
  renameHint.value = "";
  renameGroup.value = [props.path];
  renameValue.value = basename(props.path);
  try {
    data.value = await previewFile(props.path);
    if (props.allowRename && data.value.name) renameValue.value = data.value.name;
  } catch (value) {
    error.value = errorText(value);
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.modelValue, props.path],
  ([open, path]) => {
    if (open) {
      if (path === pendingPathAfterRename) {
        pendingPathAfterRename = "";
        return;
      }
      void load();
    } else {
      pendingPathAfterRename = "";
      renameHint.value = "";
    }
  },
);
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    :title="title"
    width="900px"
    top="6vh"
    append-to-body
    destroy-on-close
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div v-loading="loading" class="preview-body">
      <div v-if="allowRename" class="name-bar">
        <span class="name-bar-label">文件名</span>
        <div class="name-bar-field" :title="renameValue">
          <el-input
            size="small"
            class="name-bar-input"
            :model-value="renameStem"
            :disabled="renameApplying"
            placeholder="输入文件名（不含后缀）"
            @update:model-value="onStemInput"
            @keyup.enter="applyRename"
          />
          <span class="name-bar-ext">.{{ extOf(props.path) }}</span>
        </div>
        <span class="name-bar-label">金额</span>
        <el-input
          size="small"
          class="name-bar-amount"
          :model-value="renameAmount"
          :disabled="renameApplying"
          placeholder="无"
          @change="onAmountInput"
        />
        <el-button size="small" :icon="MagicStick" :loading="renameLoading" @click="smartRecognize">
          智能识别
        </el-button>
        <el-button size="small" type="primary" :loading="renameApplying" @click="applyRename">
          保存
        </el-button>
        <span v-if="renameHint" class="name-bar-hint">{{ renameHint }}</span>
      </div>
      <div v-if="error" class="preview-error">{{ error }}</div>
      <template v-else-if="data">
        <div
          v-if="data.dataUrl"
          ref="canvasRef"
          class="preview-canvas"
          :class="{ 'is-dragging': dragging }"
          @wheel.prevent="onWheel"
          @mousedown.prevent="startDrag"
          @mousemove="onDrag"
          @mouseup="endDrag"
          @mouseleave="endDrag"
        >
          <img
            class="preview-image"
            :style="{ width: `${zoom * 100}%` }"
            :src="data.dataUrl"
            :alt="data.name"
            draggable="false"
          />
        </div>
        <pre v-else-if="data.kind === 'text'" class="preview-text">{{ data.text || "文件为空" }}</pre>
        <div v-else class="preview-empty">
          <el-icon :size="32"><Picture v-if="data.kind === 'image'" /><Document v-else /></el-icon>
          <p>这个文件暂不支持预览</p>
        </div>
        <div v-if="data" class="preview-toolbar">
          <el-button-group v-if="data.dataUrl">
            <el-button size="small" :icon="ZoomOut" @click="zoomOut" />
            <el-button size="small" @click="zoom = 1">{{ Math.round(zoom * 100) }}%</el-button>
            <el-button size="small" :icon="ZoomIn" @click="zoomIn" />
          </el-button-group>
          <el-button v-if="data.dataUrl" size="small" :icon="Refresh" @click="zoom = 1">重置</el-button>
          <el-button size="small" @click="openExternal">外部打开</el-button>
        </div>
        <p v-if="data.kind === 'pdf'" class="preview-note">仅预览 PDF 第一页；打印内容以原文件为准。</p>
        <p v-if="data.name.toLowerCase().endsWith('.ofd')" class="preview-note">
          OFD 这里是文字摘要；要看排版请点「外部打开」用 WPS 查看。
        </p>
      </template>
    </div>
    <template #footer>
      <el-button type="primary" @click="emit('update:modelValue', false)">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.preview-body {
  min-height: 220px;
  max-height: 72vh;
  overflow: auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
}

.name-bar {
  width: 100%;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 12px;
  padding: 10px 12px;
  box-sizing: border-box;
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
}

.name-bar-label {
  font-size: 12px;
  color: var(--text-dim);
  flex: 0 0 auto;
}

.name-bar-field {
  flex: 1;
  min-width: 260px;
  display: flex;
  align-items: center;
  gap: 4px;
}

.name-bar-input {
  flex: 1;
  min-width: 0;
}

.name-bar-ext {
  flex: 0 0 auto;
  font-size: 12px;
  color: var(--text-faint);
}

.name-bar-amount {
  flex: 0 0 110px;
  width: 110px;
}

.name-bar-hint {
  flex: 1 0 100%;
  font-size: 11.5px;
  color: var(--text-faint);
}

.preview-toolbar {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  margin-top: 10px;
}

.preview-canvas {
  width: 100%;
  max-height: 66vh;
  overflow: auto;
  display: block;
  cursor: grab;
  user-select: none;
}

.preview-canvas.is-dragging {
  cursor: grabbing;
}

.preview-image {
  display: block;
  max-width: none;
  height: auto;
  margin: 0 auto;
  border-radius: var(--radius-sm);
}

.preview-text {
  width: 100%;
  max-height: 68vh;
  overflow: auto;
  margin: 0;
  padding: 14px;
  box-sizing: border-box;
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
  font: 12px/1.7 "Cascadia Mono", "JetBrains Mono", Consolas, monospace;
  white-space: pre-wrap;
  word-break: break-all;
}

.preview-error {
  width: 100%;
  padding: 16px;
  box-sizing: border-box;
  border-radius: var(--radius-sm);
  color: var(--danger);
  background: var(--danger-weak);
  font-size: 12.5px;
}

.preview-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  color: var(--text-faint);
  font-size: 12.5px;
}

.preview-empty p {
  margin: 0;
}

.preview-note {
  margin: 10px 0 0;
  font-size: 11.5px;
  color: var(--text-faint);
}
</style>
