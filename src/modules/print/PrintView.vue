<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import { invoke } from "@tauri-apps/api/core";
import { Document, FolderOpened, MagicStick, Refresh, UploadFilled, WarningFilled, Delete } from "@element-plus/icons-vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import PageHeader from "../../components/PageHeader.vue";
import FileTable from "./components/FileTable.vue";
import PrintBar from "./components/PrintBar.vue";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import HistoryDialog from "./components/HistoryDialog.vue";
import QueueClearDialog from "./components/QueueClearDialog.vue";
import RenameDialog from "./components/RenameDialog.vue";
import PreviewDialog from "./components/PreviewDialog.vue";
import { usePrintStore } from "../../stores/print";
import { isTauriRuntime } from "../../lib/tauri";
import { deleteFiles, isDirectory, onPrintProgress, onScanDetail, onScanDone } from "./api";
import type { DuplexMode } from "../../lib/config";

const store = usePrintStore();
const confirmOpen = ref(false);
const historyOpen = ref(false);
const queueClearOpen = ref(false);
const renameOpen = ref(false);
const previewOpen = ref(false);
const previewPath = ref("");
const dragActive = ref(false);

let unlistenProgress: UnlistenFn | undefined;
let unlistenScanDetail: UnlistenFn | undefined;
let unlistenScanDone: UnlistenFn | undefined;
let unlistenDrag: UnlistenFn | undefined;
let queueTimer: ReturnType<typeof setInterval> | undefined;

const duplexLabels: Record<DuplexMode, string> = {
  simplex: "单面",
  duplexlong: "双面（长边翻转）",
  duplexshort: "双面（短边翻转）",
};

const duplexLabel = computed(() => duplexLabels[store.duplex]);
const statuses = computed(() => store.fileStatuses);
function isPrintableItem(file: { printable?: boolean; name: string }): boolean {
  return file.printable ?? /\.(pdf|ofd)$/i.test(file.name);
}

const printableSelectedCount = computed(
  () => store.files.filter((file) => isPrintableItem(file) && store.selected.includes(file.path)).length,
);
const printableSelectedPages = computed(() =>
  store.files
    .filter((file) => isPrintableItem(file) && store.selected.includes(file.path))
    .reduce((sum, file) => sum + (file.pages ?? 0), 0),
);

function amountOf(file: { path: string; amount?: number | null }): number | null {
  return store.amountOverrides[file.path] ?? file.amount ?? null;
}

const amounts = computed(() => {
  const map: Record<string, number | null> = {};
  for (const file of store.files) map[file.path] = amountOf(file);
  return map;
});

const selectedAmount = computed(() =>
  store.files
    .filter((file) => store.selected.includes(file.path))
    .reduce((sum, file) => sum + (amountOf(file) ?? 0), 0),
);
const selectedMissingAmount = computed(
  () => store.files.filter((file) => store.selected.includes(file.path) && amountOf(file) === null).length,
);

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "未知错误");
}

async function chooseDirectory() {
  try {
    await store.chooseDirectory();
  } catch (error) {
    ElMessage.error(`选择目录失败：${errorText(error)}`);
  }
}

async function openDirectory() {
  if (!store.dir) return;
  try {
    await invoke("app_open_path", { path: store.dir });
  } catch (error) {
    ElMessage.error(`打开文件夹失败：${errorText(error)}`);
  }
}

function openPreview(path: string) {
  previewPath.value = path;
  previewOpen.value = true;
}

async function onDeleteFile(path: string) {
  const name = path.replace(/^.*[\\/]/, "");
  try {
    await ElMessageBox.confirm(`删除「${name}」？文件会移到回收站，可从回收站恢复。`, "删除文件", {
      type: "warning",
      confirmButtonText: "删除",
      cancelButtonText: "取消",
    });
  } catch {
    return;
  }
  try {
    await deleteFiles([path]);
    ElMessage.success(`已删除 ${name}`);
    await store.scan();
  } catch (error) {
    ElMessage.error(`删除失败：${errorText(error)}`);
  }
}

function onPreviewRenamed(_oldPath: string, newPath: string) {
  previewPath.value = newPath;
  void store.scan();
}

function isPrintInvoice(file: { printable?: boolean; name: string }): boolean {
  return isPrintableItem(file) && !/个人登机|个人登记|登机凭证|登机牌|行程校验单|滴滴.*行程/.test(file.name);
}

function selectForAmountStat() {
  const paths = store.files
    .filter((file) => isPrintInvoice(file) || /^出租车票/.test(file.name))
    .map((file) => file.path);
  store.selected = paths;
  if (paths.length) {
    ElMessage.success(`已勾选 ${paths.length} 个（打印发票 + 出租车票）`);
  } else {
    ElMessage.info("没有可统计的文件");
  }
}

function selectPrintInvoices() {
  const paths = store.files.filter(isPrintInvoice).map((file) => file.path);
  store.selected = paths;
  if (paths.length) {
    ElMessage.success(`已勾选 ${paths.length} 个打印发票`);
  } else {
    ElMessage.info("没有可打印的发票");
  }
}

function selectUnprinted() {
  const statusMap = statuses.value;
  const paths = store.files
    .filter(isPrintInvoice)
    .filter((file) => {
      const key = statusMap[file.path]?.key ?? "none";
      return key === "none" || key === "updated" || key === "failed";
    })
    .map((file) => file.path);
  store.selected = paths;
  if (paths.length) {
    ElMessage.success(`已勾选 ${paths.length} 个未打印文件`);
  } else {
    ElMessage.info("没有未打印的文件");
  }
}

async function refreshAll() {
  try {
    await Promise.all([
      store.refreshPrinters(),
      store.refreshEngine(),
      store.refreshHistory(),
      store.refreshQueue(),
    ]);
    if (store.dir) await store.scan();
    ElMessage.success("已刷新");
  } catch (error) {
    ElMessage.error(`刷新失败：${errorText(error)}`);
  }
}

function openConfirm() {
  if (!printableSelectedCount.value) {
    ElMessage.warning("请先勾选要打印的 PDF/OFD 文件");
    return;
  }
  confirmOpen.value = true;
}

async function doPrint() {
  confirmOpen.value = false;
  try {
    const report = await store.print();
    if (!report) return;
    if (report.failed.length === 0) {
      ElMessage.success(`已提交 ${report.ok.length} 个文件到打印机`);
    } else {
      ElMessage.warning(`完成 ${report.ok.length} 个，失败 ${report.failed.length} 个`);
    }
  } catch (error) {
    ElMessage.error(`打印失败：${errorText(error)}`);
  }
}

async function retryFailed() {
  try {
    const report = await store.retryFailed();
    if (report && report.failed.length === 0) {
      ElMessage.success(`重试成功，已提交 ${report.ok.length} 个文件`);
    }
  } catch (error) {
    ElMessage.error(`重试失败：${errorText(error)}`);
  }
}

async function openHistoryFolder() {
  try {
    const paths = await invoke<{ dataDir: string }>("app_get_paths");
    await invoke("app_open_path", { path: `${paths.dataDir}\\print` });
  } catch (error) {
    ElMessage.error(`打开日志目录失败：${errorText(error)}`);
  }
}

async function clearQueue() {
  queueClearOpen.value = false;
  try {
    const count = await store.clearQueue();
    ElMessage.success(`已清除 ${count} 个打印任务`);
  } catch (error) {
    ElMessage.error(`清除队列失败：${errorText(error)}`);
  }
}

async function clearPrintHistory() {
  try {
    await ElMessageBox.confirm("会删除全部打印日志记录，不影响 PDF 文件和打印队列。", "清空打印日志", {
      type: "warning",
      confirmButtonText: "清空",
      cancelButtonText: "取消",
    });
  } catch {
    return;
  }
  try {
    const count = await store.clearHistory();
    ElMessage.success(`已清空 ${count} 条打印日志`);
  } catch (error) {
    ElMessage.error(`清空打印日志失败：${errorText(error)}`);
  }
}

async function resolveDroppedDir(path: string): Promise<string | null> {
  try {
    if (await isDirectory(path)) return path;
  } catch {
    /* ignore and fall through to parent directory */
  }
  const match = path.match(/^(.*)[\\/][^\\/]+$/);
  return match ? match[1] : null;
}

onMounted(async () => {
  if (isTauriRuntime()) {
    // 事件监听先于 store.init 注册，避免启动时自动扫描的首批金额更新丢失。
    unlistenProgress = await onPrintProgress((progress) => store.onProgress(progress));
    unlistenScanDetail = await onScanDetail((detail) => store.applyScanDetail(detail));
    unlistenScanDone = await onScanDone((payload) => store.finishScanDetails(payload.dir));
  }
  try {
    await store.init();
  } catch (error) {
    ElMessage.error(`初始化失败：${errorText(error)}`);
  }
  queueTimer = setInterval(() => {
    if (!store.printing && store.printer) void store.refreshQueue();
  }, 5000);
  if (!isTauriRuntime()) return;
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
      const first = payload.paths?.[0];
      if (!first) return;
      const dir = await resolveDroppedDir(first);
      if (!dir) {
        ElMessage.warning("请拖入一个文件夹（或发票文件）");
        return;
      }
      try {
        await store.setDirectory(dir);
        ElMessage.success(`已切换到 ${dir}`);
      } catch (error) {
        ElMessage.error(`打开拖入的目录失败：${errorText(error)}`);
      }
    }
  });
});

onUnmounted(() => {
  if (queueTimer) clearInterval(queueTimer);
  unlistenProgress?.();
  unlistenScanDetail?.();
  unlistenScanDone?.();
  unlistenDrag?.();
});
</script>

<template>
  <div class="page print-page">
    <PageHeader title="打印中心" subtitle="管理目录里的发票与打印文件；点文件名可预览，预览里可直接改名；PDF/OFD 可批量打印。">
      <el-tooltip content="打印日志" placement="bottom">
        <el-button :icon="Document" circle plain aria-label="打印日志" @click="historyOpen = true" />
      </el-tooltip>
      <el-button
        v-if="store.queueJobs.length"
        type="danger"
        plain
        :icon="Delete"
        @click="queueClearOpen = true"
      >
        清除队列（{{ store.queueJobs.length }}）
      </el-button>
      <el-button :icon="Refresh" plain @click="refreshAll">刷新</el-button>
    </PageHeader>

    <section class="dir-card card">
      <span class="dir-label">目录</span>
      <el-input :model-value="store.dir" readonly placeholder="选择一个存放发票文件的文件夹" class="dir-input">
        <template #prefix>
          <el-icon><FolderOpened /></el-icon>
        </template>
      </el-input>
      <el-button type="primary" @click="chooseDirectory">浏览</el-button>
      <el-tooltip content="在资源管理器中打开文件夹" placement="top">
        <el-button :icon="FolderOpened" circle plain :disabled="!store.dir" @click="openDirectory" />
      </el-tooltip>
      <el-button type="primary" plain :icon="MagicStick" :disabled="!store.dir" @click="renameOpen = true">
        智能改名
      </el-button>
    </section>

    <section class="table-card card">
      <div v-if="!store.dir" class="empty-dir">
        <div class="empty-icon"><el-icon :size="30"><UploadFilled /></el-icon></div>
        <h3>先选择一个文件夹</h3>
        <p>扫描其中的 PDF、XML 和图片文件；也可以直接把文件夹拖进窗口。</p>
        <el-button type="primary" @click="chooseDirectory">选择文件夹</el-button>
      </div>
      <template v-else>
        <div class="table-wrap">
          <FileTable
            :files="store.files"
            :selected="store.selected"
            :amounts="amounts"
            :statuses="statuses"
            :loading="store.loadingFiles"
            @toggle="store.toggle"
            @set-selected="store.setSelected"
            @set-all="store.setAll"
            @preview-file="openPreview"
            @update-amount="store.setAmount"
            @delete-file="onDeleteFile"
          />
        </div>
        <footer class="selection-bar">
          <span class="sel-count">已选 <b>{{ store.selectedCount }}</b> / 共 {{ store.totalCount }}</span>
          <span class="sel-pages">
            · 可打印 {{ printableSelectedCount }} 个 · {{ printableSelectedPages }} 页 · 合计 ¥{{ selectedAmount.toFixed(2) }}
            <span v-if="selectedMissingAmount">（{{ selectedMissingAmount }} 个待填）</span>
          </span>
          <span class="spacer" />
          <el-button link @click="store.setAll(true)">全选</el-button>
          <el-button size="small" type="primary" plain @click="selectForAmountStat">勾选统计金额</el-button>
          <el-button size="small" type="primary" plain @click="selectPrintInvoices">选择打印发票</el-button>
          <el-button size="small" plain @click="selectUnprinted">勾选未打印发票</el-button>
          <el-button link @click="store.invert()">反选</el-button>
          <el-button link @click="store.clearSelection()">清空</el-button>
        </footer>
      </template>
    </section>

    <section v-if="store.failures.length" class="failure-card card">
      <div class="failure-head">
        <el-icon class="failure-icon" :size="16"><WarningFilled /></el-icon>
        <b>{{ store.failures.length }} 个文件打印失败</b>
        <span class="spacer" />
        <el-button size="small" type="danger" plain @click="retryFailed">重试失败项</el-button>
      </div>
      <ul class="failure-list">
        <li v-for="item in store.failures" :key="item.path">
          <span class="fail-name" :title="item.path">{{ item.name }}</span>
          <span class="fail-reason">{{ item.reason }}</span>
        </li>
      </ul>
    </section>

    <PrintBar
      :printers="store.printers"
      :printer="store.printer"
      :copies="store.copies"
      :duplex="store.duplex"
      :printing="store.printing"
      :progress="store.progress"
      :progress-percent="store.progressPercent"
      :selected-count="printableSelectedCount"
      :engine-available="store.engine?.available ?? true"
      :supports-duplex="store.supportsDuplex"
      :printer-info="store.currentPrinter"
      @update:printer="store.setPrinter"
      @update:copies="store.setCopies"
      @update:duplex="store.setDuplex"
      @refresh="store.refreshPrinters()"
      @print="openConfirm"
    />

    <ConfirmDialog
      v-model="confirmOpen"
      :file-count="printableSelectedCount"
      :page-count="printableSelectedPages"
      :copies="store.copies"
      :duplex-label="duplexLabel"
      :printer="store.printer"
      :engine-available="store.engine?.available ?? true"
      @confirm="doPrint"
    />

    <HistoryDialog
      v-model="historyOpen"
      :entries="store.history"
      :loading="store.historyLoading"
      @refresh="store.refreshHistory()"
      @open-folder="openHistoryFolder"
      @clear="clearPrintHistory"
    />

    <QueueClearDialog
      v-model="queueClearOpen"
      :printer="store.printer"
      :count="store.queueJobs.length"
      @confirm="clearQueue"
    />

    <RenameDialog
      v-model="renameOpen"
      :dir="store.dir"
      @applied="store.scan()"
    />

    <PreviewDialog v-model="previewOpen" :path="previewPath" allow-rename @renamed="onPreviewRenamed" />

    <div v-if="dragActive" class="drop-overlay">
      <div class="drop-box">
        <el-icon :size="42"><UploadFilled /></el-icon>
        <h3>松开以扫描该文件夹</h3>
        <p>会自动列出其中的发票文件</p>
      </div>
    </div>
  </div>
</template>

<style scoped>
.print-page {
  position: relative;
}

.dir-card {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 14px;
}

.dir-label {
  font-size: 12px;
  color: var(--text-dim);
  padding-left: 2px;
}

.dir-input {
  flex: 1;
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

.selection-bar {
  flex: 0 0 auto;
  height: 42px;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 16px;
  border-top: 1px solid var(--line);
  background: color-mix(in srgb, var(--bg) 45%, var(--panel));
  font-size: 12.5px;
  color: var(--text-dim);
}

.sel-count b {
  color: var(--accent);
  font-size: 14px;
  font-weight: 700;
}

.sel-pages {
  color: var(--text-faint);
}

.bar-divider {
  width: 1px;
  height: 14px;
  background: var(--line);
  margin: 0 2px;
}

.empty-dir {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--text-dim);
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

.empty-dir h3 {
  margin: 0;
  font-size: 16px;
  color: var(--text);
}

.empty-dir p {
  margin: 0 0 10px;
  font-size: 12.5px;
  color: var(--text-faint);
}

.failure-card {
  flex: 0 0 auto;
  border-color: color-mix(in srgb, var(--danger) 30%, var(--line));
  padding: 10px 14px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 150px;
}

.failure-head {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
}

.failure-icon {
  color: var(--danger);
}

.failure-list {
  margin: 0;
  padding: 0;
  list-style: none;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.failure-list li {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 12px;
}

.fail-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text);
}

.fail-reason {
  color: var(--danger);
  flex: 0 0 auto;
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
