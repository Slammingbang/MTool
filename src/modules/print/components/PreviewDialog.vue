<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { invoke } from "@tauri-apps/api/core";
import { Document, Picture, Refresh, ZoomIn, ZoomOut } from "@element-plus/icons-vue";
import { previewFile, type PreviewData } from "../api";

const props = defineProps<{
  modelValue: boolean;
  path: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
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

const title = computed(() => data.value?.name || "文件预览");

function errorText(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.message;
  return String(value ?? "未知错误");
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

async function load() {
  if (!props.path) return;
  loading.value = true;
  error.value = "";
  data.value = null;
  zoom.value = 1;
  try {
    data.value = await previewFile(props.path);
  } catch (value) {
    error.value = errorText(value);
  } finally {
    loading.value = false;
  }
}

watch(
  () => [props.modelValue, props.path],
  ([open]) => {
    if (open) void load();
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
