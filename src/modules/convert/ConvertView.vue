<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch, type Component } from "vue";
import { ElMessage } from "element-plus";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  Document,
  Download,
  Files,
  FolderOpened,
  MagicStick,
  Picture,
  Refresh,
  Tickets,
  UploadFilled,
} from "@element-plus/icons-vue";
import PageHeader from "../../components/PageHeader.vue";
import ConvertTable from "./components/ConvertTable.vue";
import PreviewDialog from "../print/components/PreviewDialog.vue";
import { useAppStore } from "../../stores/app";
import { isTauriRuntime } from "../../lib/tauri";
import { clampDpi, type ConvertImageFormat } from "../../lib/config";
import {
  OPERATIONS,
  findOperation,
  isAccepted,
  type OperationDef,
  type OperationId,
} from "./operations";
import {
  convertEngineStatus,
  convertProbe,
  convertRun,
  onConvertProgress,
  type ConvertEngineStatus,
  type ConvertProgress,
  type ProbeItem,
} from "./api";

interface FileItem {
  path: string;
  name: string;
  size: number;
  status: "idle" | "running" | "done" | "fail";
  reason: string;
  outputs: string[];
}

const app = useAppStore();

const operation = ref<OperationId>("office2pdf");
const files = ref<FileItem[]>([]);
const outputDir = ref("");
const imageFormat = ref<ConvertImageFormat>("png");
const dpi = ref(300);
const overwrite = ref(false);
const engine = ref<ConvertEngineStatus | null>(null);
const running = ref(false);
const progress = ref<ConvertProgress>({ index: 0, total: 0, name: "", ok: null });
const dragActive = ref(false);
const previewOpen = ref(false);
const previewPath = ref("");
const customDir = ref(false);

let unlistenProgress: UnlistenFn | undefined;
let unlistenDrag: UnlistenFn | undefined;

const iconMap: Record<string, Component> = { Document, Files, Picture, MagicStick, Tickets };

const currentOp = computed<OperationDef>(() => findOperation(operation.value) ?? OPERATIONS[0]);
const hasImageFormat = computed(() => currentOp.value.options?.includes("imageFormat") ?? false);
const hasDpi = computed(() => currentOp.value.options?.includes("dpi") ?? false);

const opAvailable = computed(() => {
  const def = currentOp.value;
  if (!def.office) return true;
  const status = engine.value;
  if (!status) return true;
  if (def.office === "any") return status.office;
  if (def.office === "word") return status.word;
  if (def.office === "excel") return status.excel;
  if (def.office === "powerpoint") return status.powerpoint;
  return true;
});

const officeWarning = computed(() => {
  const def = currentOp.value;
  if (def.office === "word") return "此转换需要本机安装 Microsoft Word。";
  if (def.office === "excel") return "此转换需要本机安装 Microsoft Excel。";
  if (def.office === "powerpoint") return "此转换需要本机安装 Microsoft PowerPoint。";
  return "文档转 PDF 需要本机安装 Microsoft Office。";
});

const officeMissing = computed(() => !!engine.value && !engine.value.office && !!currentOp.value.office);
const pdfMissing = computed(
  () => !!engine.value && !engine.value.pdfium && currentOp.value.accept.includes("pdf"),
);

const doneCount = computed(() => files.value.filter((file) => file.status === "done").length);
const failCount = computed(() => files.value.filter((file) => file.status === "fail").length);
const percent = computed(() =>
  progress.value.total ? Math.round((progress.value.index / progress.value.total) * 100) : 0,
);
const canConvert = computed(
  () => files.value.length > 0 && !!outputDir.value && !running.value && opAvailable.value,
);

function iconOf(name: string): Component {
  return iconMap[name] ?? Document;
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "未知错误");
}

function persist() {
  app.config.modules.convert = {
    lastDir: outputDir.value,
    lastOperation: operation.value,
    imageFormat: imageFormat.value,
    dpi: dpi.value,
    overwrite: overwrite.value,
    customDir: customDir.value,
  };
  app.persist();
}

async function refreshEngine() {
  try {
    engine.value = await convertEngineStatus();
  } catch (error) {
    console.warn("引擎检测失败", error);
    engine.value = null;
  }
}

async function chooseOutput() {
  try {
    const picked = await open({
      directory: true,
      multiple: false,
      title: "选择输出目录",
      defaultPath: outputDir.value || undefined,
    });
    if (typeof picked === "string" && picked) {
      outputDir.value = picked;
      customDir.value = true;
      persist();
    }
  } catch (error) {
    ElMessage.error(`选择目录失败：${errorText(error)}`);
  }
}

async function openOutput() {
  if (!outputDir.value) return;
  try {
    await invoke("convert_ensure_dir", { path: outputDir.value });
    await invoke("app_open_path", { path: outputDir.value });
  } catch (error) {
    ElMessage.error(`打开目录失败：${errorText(error)}`);
  }
}

async function pickFiles() {
  try {
    const picked = await open({
      multiple: true,
      title: `添加${currentOp.value.name}文件`,
      filters: [{ name: currentOp.value.name, extensions: currentOp.value.accept }],
      defaultPath: outputDir.value || undefined,
    });
    const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    await addPaths(paths);
  } catch (error) {
    ElMessage.error(`添加文件失败：${errorText(error)}`);
  }
}

async function addPaths(paths: string[]) {
  if (!paths.length) return;
  const def = currentOp.value;
  let rejected = 0;
  const incoming: string[] = [];
  for (const path of paths) {
    if (!isAccepted(def, path)) {
      rejected += 1;
      continue;
    }
    if (files.value.some((file) => file.path === path)) continue;
    incoming.push(path);
  }
  if (incoming.length) {
    let probes: ProbeItem[] = [];
    try {
      probes = await convertProbe(incoming);
    } catch (error) {
      console.warn("读取文件信息失败", error);
      probes = incoming.map((path) => ({
        path,
        name: path.split(/[\\/]/).pop() || path,
        size: 0,
        isFile: true,
      }));
    }
    for (const probe of probes) {
      if (!probe.isFile) {
        rejected += 1;
        continue;
      }
      if (files.value.some((file) => file.path === probe.path)) continue;
      files.value.push({
        path: probe.path,
        name: probe.name,
        size: probe.size,
        status: "idle",
        reason: "",
        outputs: [],
      });
    }
  }
  if (rejected) ElMessage.warning(`已忽略 ${rejected} 个格式不符的文件`);
  persist();
}

async function removeFile(path: string) {
  const item = files.value.find((file) => file.path === path);
  if (!item) return;
  const remaining = files.value.filter((file) => file.path !== path);
  // 只删除本行生成、且已无其他行引用的成品文件；原文件不动。
  const referenced = new Set(remaining.flatMap((file) => file.outputs));
  const candidates = item.outputs.filter((output) => !referenced.has(output));
  if (candidates.length) {
    try {
      const probes = await convertProbe(candidates);
      const existing = probes.filter((probe) => probe.isFile).map((probe) => probe.path);
      if (existing.length) {
        await invoke("app_delete_files", { paths: existing });
        ElMessage.success(`已删除 ${existing.length} 个转换文件（可在回收站恢复）`);
      }
    } catch (error) {
      ElMessage.warning(`删除转换文件失败：${errorText(error)}`);
    }
  }
  files.value = remaining;
}

function clearAll() {
  if (running.value) return;
  files.value = [];
}

function selectOp(def: OperationDef) {
  if (running.value || operation.value === def.id) return;
  if (files.value.length) {
    files.value = [];
    ElMessage.info("切换转换类型，已清空文件列表");
  }
  operation.value = def.id;
  persist();
}

function onImageFormatChange(value: unknown) {
  imageFormat.value = value === "jpg" ? "jpg" : "png";
  persist();
}

function openResult(path: string) {
  invoke("app_open_file", { path }).catch((error) => ElMessage.error(`打开失败：${errorText(error)}`));
}

function openPreview(path: string) {
  if (!path) return;
  previewPath.value = path;
  previewOpen.value = true;
}

function openFolder(path: string) {
  invoke("app_open_path", { path }).catch((error) =>
    ElMessage.error(`打开目录失败：${errorText(error)}`),
  );
}

function onProgress(next: ConvertProgress) {
  progress.value = next;
  if (next.ok === null) {
    const target =
      files.value.find((file) => file.name === next.name && file.status === "idle") ??
      files.value.find((file) => file.name === next.name);
    if (target) target.status = "running";
  } else {
    const target =
      files.value.find((file) => file.name === next.name && file.status === "running") ??
      files.value.find((file) => file.name === next.name);
    if (target) target.status = next.ok ? "done" : "fail";
  }
}

async function startConvert() {
  if (running.value) return;
  if (!files.value.length) {
    ElMessage.warning("请先添加要转换的文件");
    return;
  }
  if (!outputDir.value) {
    ElMessage.warning("请选择输出目录");
    return;
  }
  if (!opAvailable.value) {
    ElMessage.warning(officeWarning.value);
    return;
  }
  running.value = true;
  progress.value = { index: 0, total: files.value.length, name: "", ok: null };
  for (const file of files.value) {
    file.status = "idle";
    file.reason = "";
    file.outputs = [];
  }
  try {
    const report = await convertRun(
      operation.value,
      files.value.map((file) => file.path),
      outputDir.value,
      { imageFormat: imageFormat.value, dpi: dpi.value, overwrite: overwrite.value },
    );
    for (const result of report.results) {
      const item = files.value.find((file) => file.path === result.input);
      if (!item) continue;
      item.status = result.ok ? "done" : "fail";
      item.reason = result.reason ?? "";
      item.outputs = result.outputs ?? [];
    }
    if (report.failCount === 0) {
      ElMessage.success(`转换完成：成功 ${report.okCount} 个文件`);
    } else {
      ElMessage.warning(`完成 ${report.okCount} 个，失败 ${report.failCount} 个`);
    }
  } catch (error) {
    ElMessage.error(`转换失败：${errorText(error)}`);
  } finally {
    running.value = false;
    progress.value = { index: 0, total: 0, name: "", ok: null };
  }
}

watch([imageFormat, dpi, overwrite], () => persist());

onMounted(async () => {
  try {
    await app.init();
  } catch (error) {
    console.warn("初始化失败", error);
  }
  const config = app.config.modules.convert;
  customDir.value = config.customDir === true;
  outputDir.value = config.lastDir ?? "";
  if (findOperation(config.lastOperation)) operation.value = config.lastOperation as OperationId;
  imageFormat.value = config.imageFormat === "jpg" ? "jpg" : "png";
  dpi.value = clampDpi(Number(config.dpi));
  overwrite.value = config.overwrite === true;
  // 没手动选过输出目录时，默认用本地数据目录下的 convert 子文件夹，而不是系统桌面。
  if (!customDir.value || !outputDir.value) {
    try {
      const paths = await invoke<{ dataDir: string }>("app_get_paths");
      if (paths?.dataDir) outputDir.value = `${paths.dataDir}\\convert`;
    } catch {
      /* 读取路径失败就留空，让用户手动选择 */
    }
  }
  if (outputDir.value) {
    void invoke("convert_ensure_dir", { path: outputDir.value }).catch(() => {
      /* 创建失败不阻塞，转换时后端还会再建一次 */
    });
  }
  await refreshEngine();
  if (!isTauriRuntime()) return;
  unlistenProgress = await onConvertProgress(onProgress);
  unlistenDrag = await getCurrentWebview().onDragDropEvent(async (event) => {
    const payload = event.payload as { type: string; paths?: string[] };
    if (payload.type === "enter" || payload.type === "over") {
      dragActive.value = true;
      return;
    }
    if (payload.type === "leave") {
      dragActive.value = false;
      return;
    }
    if (payload.type === "drop") {
      dragActive.value = false;
      await addPaths(payload.paths ?? []);
    }
  });
});

onUnmounted(() => {
  unlistenProgress?.();
  unlistenDrag?.();
});
</script>

<template>
  <div class="page convert-page">
    <PageHeader title="文件转换" subtitle="PDF、Word、Excel、PPT、图片格式互转，全部在本机离线完成。">
      <el-button :icon="Refresh" plain @click="refreshEngine">刷新引擎</el-button>
    </PageHeader>

    <el-alert
      v-if="officeMissing"
      class="tip"
      type="warning"
      show-icon
      :closable="false"
      :title="officeWarning"
    >
      <template #default>
        未检测到可用的 Microsoft Office。文档类转换可能无法使用；PDF 与图片相关功能不受影响。
      </template>
    </el-alert>
    <el-alert
      v-if="pdfMissing"
      class="tip"
      type="error"
      show-icon
      :closable="false"
      title="未找到 PDF 解析库（pdfium.dll），PDF 相关功能不可用。"
    />

    <section class="op-card card">
      <button
        v-for="def in OPERATIONS"
        :key="def.id"
        class="op-item"
        :class="{ active: def.id === operation }"
        :disabled="running"
        @click="selectOp(def)"
      >
        <span class="op-icon"><el-icon :size="18"><component :is="iconOf(def.icon)" /></el-icon></span>
        <span class="op-text">
          <b>{{ def.name }}</b>
          <span>{{ def.desc }}</span>
        </span>
      </button>
    </section>

    <section class="io-bar card">
      <span class="io-label">输出到</span>
      <el-input :model-value="outputDir" readonly placeholder="选择转换结果的保存位置" class="dir-input">
        <template #prefix>
          <el-icon><FolderOpened /></el-icon>
        </template>
      </el-input>
      <el-button type="primary" plain @click="chooseOutput">浏览</el-button>
      <el-tooltip content="在资源管理器中打开输出目录" placement="top">
        <el-button :icon="FolderOpened" circle plain :disabled="!outputDir" @click="openOutput" />
      </el-tooltip>

      <template v-if="hasImageFormat">
        <span class="io-divider" />
        <span class="io-label">图片格式</span>
        <el-select
          :model-value="imageFormat"
          style="width: 88px"
          @update:model-value="onImageFormatChange"
        >
          <el-option label="PNG" value="png" />
          <el-option label="JPG" value="jpg" />
        </el-select>
      </template>
      <template v-if="hasDpi">
        <span class="io-label">清晰度</span>
        <el-input-number v-model="dpi" :min="72" :max="600" :step="50" controls-position="right" style="width: 108px" />
        <span class="io-unit">DPI</span>
      </template>

      <span class="io-divider" />
      <el-checkbox v-model="overwrite">覆盖同名文件</el-checkbox>
    </section>

    <section class="table-card card">
      <div v-if="!files.length" class="empty-state">
        <div class="empty-icon"><el-icon :size="30"><UploadFilled /></el-icon></div>
        <h3>{{ currentOp.name }}</h3>
        <p>{{ currentOp.desc }}。把文件拖进窗口，或点击下方按钮添加。</p>
        <el-button type="primary" @click="pickFiles">添加文件</el-button>
      </div>
      <template v-else>
        <div class="table-wrap">
          <ConvertTable
            :files="files"
            :running="running"
            :merge="!!currentOp.merge"
            @remove="removeFile"
            @preview="openPreview"
            @open="openResult"
            @open-folder="openFolder"
          />
        </div>
        <footer class="table-foot">
          <span>共 <b>{{ files.length }}</b> 个文件</span>
          <span v-if="currentOp.merge" class="merge-hint">· 将合并为一个 PDF</span>
          <span class="merge-hint">· 点文件名或结果可预览</span>
          <span class="spacer" />
          <el-button link :disabled="running" @click="pickFiles">继续添加</el-button>
          <el-button link :disabled="running" @click="clearAll">清空</el-button>
        </footer>
      </template>
    </section>

    <footer class="action-bar">
      <span class="summary">
        <template v-if="doneCount || failCount">
          成功 <b class="ok">{{ doneCount }}</b>
          <span v-if="failCount"> · 失败 <b class="fail">{{ failCount }}</b></span>
        </template>
        <template v-else>待转换 {{ files.length }} 个文件</template>
      </span>
      <span class="spacer" />
      <template v-if="running">
        <el-progress :percentage="percent" :stroke-width="8" :show-text="false" class="prog" />
        <span class="running-text">{{ progress.name || "准备中…" }}</span>
      </template>
      <el-button type="primary" size="large" :loading="running" :disabled="!canConvert" @click="startConvert">
        <el-icon v-if="!running" style="margin-right: 6px"><Download /></el-icon>
        开始转换
      </el-button>
    </footer>

    <PreviewDialog v-model="previewOpen" :path="previewPath" />

    <div v-if="dragActive" class="drop-overlay">
      <div class="drop-box">
        <el-icon :size="42"><UploadFilled /></el-icon>
        <h3>松开以添加文件</h3>
        <p>当前仅接受：{{ currentOp.accept.map((ext) => `.${ext}`).join("、") }}</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.convert-page {
  position: relative;
}

.tip {
  flex: 0 0 auto;
  border-radius: var(--radius-sm);
}

.op-card {
  flex: 0 0 auto;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 8px;
  padding: 10px;
}

.op-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 10px 11px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--panel);
  cursor: pointer;
  text-align: left;
  transition: border-color 0.14s ease, background 0.14s ease, box-shadow 0.14s ease;
  min-width: 0;
}

.op-item:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--line));
  background: color-mix(in srgb, var(--accent) 4%, var(--panel));
}

.op-item.active {
  border-color: var(--accent);
  background: var(--accent-weak);
  box-shadow: inset 0 0 0 1px var(--accent);
}

.op-item:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}

.op-icon {
  flex: 0 0 auto;
  width: 34px;
  height: 34px;
  border-radius: 9px;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--accent-weak);
}

.op-item.active .op-icon {
  color: #fff;
  background: var(--accent);
}

.op-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.32;
}

.op-text b {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.op-text span {
  font-size: 11px;
  color: var(--text-faint);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.io-bar {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  padding: 10px 14px;
}

.io-label {
  font-size: 12px;
  color: var(--text-dim);
}

.io-unit {
  font-size: 11px;
  color: var(--text-faint);
}

.io-divider {
  width: 1px;
  height: 18px;
  background: var(--line);
  margin: 0 2px;
}

.dir-input {
  flex: 1;
  min-width: 220px;
}

.dir-input :deep(.el-input__inner) {
  font-family: "Cascadia Mono", "JetBrains Mono", Consolas, monospace;
  font-size: 12px;
}

.table-card {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.table-wrap {
  flex: 1;
  min-height: 0;
}

.table-foot {
  flex: 0 0 auto;
  height: 40px;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 16px;
  border-top: 1px solid var(--line);
  background: color-mix(in srgb, var(--bg) 45%, var(--panel));
  font-size: 12.5px;
  color: var(--text-dim);
}

.table-foot b {
  color: var(--text);
}

.merge-hint {
  color: var(--text-faint);
}

.empty-state {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--text-dim);
  padding: 24px;
}

.empty-icon {
  width: 66px;
  height: 66px;
  border-radius: 20px;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--accent-weak);
  margin-bottom: 4px;
}

.empty-state h3 {
  margin: 0;
  font-size: 16px;
  color: var(--text);
}

.empty-state p {
  margin: 0 0 10px;
  font-size: 12.5px;
  color: var(--text-faint);
  max-width: 420px;
  text-align: center;
}

.action-bar {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 4px 2px 0;
}

.summary {
  font-size: 12.5px;
  color: var(--text-dim);
}

.summary b {
  font-size: 14px;
  font-weight: 700;
}

.summary b.ok {
  color: var(--success);
}

.summary b.fail {
  color: var(--danger);
}

.prog {
  width: 190px;
}

.running-text {
  font-size: 12px;
  color: var(--text-dim);
  max-width: 180px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.drop-overlay {
  position: absolute;
  inset: 0;
  z-index: 50;
  background: color-mix(in srgb, var(--bg) 72%, transparent);
  backdrop-filter: blur(4px);
  display: grid;
  place-items: center;
  pointer-events: none;
}

.drop-box {
  border: 2px dashed var(--accent);
  border-radius: 20px;
  padding: 40px 64px;
  text-align: center;
  color: var(--accent);
  background: var(--panel);
  box-shadow: var(--shadow);
}

.drop-box h3 {
  margin: 12px 0 4px;
  font-size: 17px;
}

.drop-box p {
  margin: 0;
  font-size: 12.5px;
  color: var(--text-dim);
}
</style>
