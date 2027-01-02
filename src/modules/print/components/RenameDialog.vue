<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import { MagicStick, Refresh } from "@element-plus/icons-vue";
import { deleteFiles, renameApply, renameScan, type RenameItem } from "../api";
import PreviewDialog from "./PreviewDialog.vue";

const props = defineProps<{
  modelValue: boolean;
  dir: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
  applied: [];
}>();

const items = ref<RenameItem[]>([]);
const selected = ref<string[]>([]);
const loading = ref(false);
const applying = ref(false);
const loadError = ref("");
const previewOpen = ref(false);
const previewPath = ref("");
const tableRef = ref<any>(null);

const selectedCount = computed(() => selected.value.length);
const selectableCount = computed(
  () => items.value.filter((item) => canSelect(item)).length,
);

const statusLabels: Record<RenameItem["status"], string> = {
  ready: "可改名",
  ocr: "OCR 识别",
  same: "已符合",
  duplicate: "重复文件",
  manual: "需确认",
};

const statusTypes: Record<RenameItem["status"], "success" | "warning" | "info" | "danger"> = {
  ready: "success",
  ocr: "warning",
  same: "info",
  duplicate: "danger",
  manual: "danger",
};

function canSelect(item: RenameItem): boolean {
  return Boolean(item.newName.trim()) && item.status !== "duplicate" && item.status !== "same";
}

function onSelectionChange(rows: RenameItem[]) {
  selected.value = rows.map((row) => row.oldPath);
}

function splitName(name: string): { stem: string; ext: string } {
  const match = name.match(/^(.*)\.([A-Za-z0-9]+)$/);
  return match ? { stem: match[1], ext: match[2] } : { stem: name, ext: "" };
}

function stemOfName(name: string): string {
  return splitName(name).stem;
}

function extOfPath(path: string): string {
  const match = path.match(/\.([A-Za-z0-9]+)$/);
  return match ? match[1] : "";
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

function updateStem(row: any, value: string) {
  const ext = extOfPath(row.oldPath);
  row.newName = ext ? `${value}.${ext}` : value;
}

function statusLabel(row: any): string {
  return statusLabels[row.status as RenameItem["status"]] ?? "需确认";
}

function statusType(row: any): "success" | "warning" | "info" | "danger" {
  return statusTypes[row.status as RenameItem["status"]] ?? "danger";
}

async function load() {
  if (!props.dir) {
    loadError.value = "请先在打印页选择一个目录";
    items.value = [];
    return;
  }
  loading.value = true;
  loadError.value = "";
  selected.value = [];
  try {
    items.value = await renameScan(props.dir);
    selected.value = [];
    await nextTick();
    const table = tableRef.value;
    if (table) {
      table.clearSelection();
      const rows = items.value.filter((item) => canSelect(item));
      for (const row of rows) table.toggleRowSelection(row, true);
      selected.value = rows.map((row) => row.oldPath);
    }
  } catch (error) {
    loadError.value = errorText(error);
    items.value = [];
  } finally {
    loading.value = false;
  }
}

function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error ?? "未知错误");
}

async function removeRow(row: any) {
  try {
    await ElMessageBox.confirm(`删除「${row.oldName}」？文件会移到回收站。`, "删除文件", {
      type: "warning",
      confirmButtonText: "删除",
      cancelButtonText: "取消",
    });
  } catch {
    return;
  }
  try {
    await deleteFiles([row.oldPath]);
    items.value = items.value.filter((item) => item.oldPath !== row.oldPath);
    selected.value = selected.value.filter((path) => path !== row.oldPath);
    ElMessage.success("已删除");
  } catch (error) {
    ElMessage.error(`删除失败：${errorText(error)}`);
  }
}

function openPreview(path: string) {
  previewPath.value = path;
  previewOpen.value = true;
}

async function apply() {
  const chosen = items.value.filter(
    (item) => selected.value.includes(item.oldPath) && canSelect(item),
  );
  if (!chosen.length) {
    ElMessage.warning("请先勾选要改名的文件");
    return;
  }
  try {
    await ElMessageBox.confirm(
      `会重命名 ${chosen.length} 个文件，原文件不会被删除。`,
      "确认改名",
      {
        type: "warning",
        confirmButtonText: "开始改名",
        cancelButtonText: "取消",
      },
    );
  } catch {
    return;
  }
  applying.value = true;
  try {
    const result = await renameApply(
      chosen.map((item) => ({ oldPath: item.oldPath, newName: item.newName.trim() })),
    );
    if (result.failed.length) {
      ElMessage.warning(`成功 ${result.ok.length} 个，失败 ${result.failed.length} 个`);
      await ElMessageBox.alert(
        result.failed.map((item) => `${item.name}：${item.reason}`).join("\n"),
        "改名失败",
        { type: "warning", confirmButtonText: "知道了" },
      );
    } else {
      ElMessage.success(`已重命名 ${result.ok.length} 个文件`);
    }
    emit("applied");
    // 改名成功后不再整目录重扫（慢，且会因主名变化再判一次）；只就地更新已改名的行。
    const failedNames = new Set(result.failed.map((item) => item.name));
    const dir = props.dir.replace(/[\\/]+$/, "");
    items.value = items.value.map((item) => {
      if (!chosen.some((choice) => choice.oldPath === item.oldPath)) return item;
      const newName = item.newName.trim();
      if (failedNames.has(newName)) return item;
      return {
        ...item,
        oldName: newName,
        oldPath: `${dir}\\${newName}`,
        status: "same" as const,
        detail: "已重命名",
      };
    });
    selected.value = [];
    tableRef.value?.clearSelection();
  } catch (error) {
    ElMessage.error(`改名失败：${errorText(error)}`);
  } finally {
    applying.value = false;
  }
}

watch(
  () => props.modelValue,
  (open) => {
    if (open) void load();
  },
);
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="智能改名"
    width="980px"
    align-center
    class="rename-dialog"
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="rename-toolbar">
      <div class="rename-summary">
        <el-icon class="rename-icon" :size="16"><MagicStick /></el-icon>
        <span>识别 PDF、XML 和图片；图片使用离线 OCR</span>
      </div>
      <span class="spacer" />
      <span class="rename-count">已选 {{ selectedCount }} / {{ selectableCount }}</span>
      <el-button size="small" :icon="Refresh" :loading="loading" @click="load">重新识别</el-button>
    </div>

    <div v-if="loadError" class="rename-error">{{ loadError }}</div>

    <el-table
      v-else
      ref="tableRef"
      :data="items"
      row-key="oldPath"
      height="480"
      v-loading="loading"
      element-loading-text="正在识别文件…"
      @selection-change="onSelectionChange"
    >
      <el-table-column type="selection" width="46" :selectable="canSelect" />
      <el-table-column label="原文件名" min-width="200">
        <template #default="{ row }">
          <button type="button" class="old-name name-link" :title="row.oldPath" @click="openPreview(row.oldPath)">
            {{ row.oldName }}
          </button>
        </template>
      </el-table-column>
      <el-table-column label="类型" width="90">
        <template #default="{ row }">
          <el-tag size="small" effect="light" round>{{ row.kind }}</el-tag>
        </template>
      </el-table-column>
      <el-table-column label="新文件名" min-width="400">
        <template #default="{ row }">
          <div class="name-edit-row" :title="row.newName">
            <el-input
              size="small"
              class="name-edit-input"
              :model-value="stemOfName(row.newName)"
              :disabled="row.status === 'duplicate'"
              :placeholder="row.status === 'manual' ? '请输入文件名（不含后缀）' : ''"
              @update:model-value="(value: string) => updateStem(row, value)"
            />
            <span class="name-ext">.{{ extOfPath(row.oldPath) }}</span>
          </div>
        </template>
      </el-table-column>
      <el-table-column label="金额" width="110">
        <template #default="{ row }">
          <el-input
            size="small"
            :model-value="amountOfName(row.newName)"
            :disabled="row.status === 'duplicate'"
            placeholder="无"
            @change="(value: string) => (row.newName = withAmount(row.newName, value.trim()))"
          />
        </template>
      </el-table-column>
      <el-table-column label="识别结果" width="115">
        <template #default="{ row }">
          <el-tag :type="statusType(row)" size="small" effect="light" round>
            {{ statusLabel(row) }}
          </el-tag>
        </template>
      </el-table-column>
      <el-table-column label="说明" min-width="180">
        <template #default="{ row }">
          <span class="detail-text" :title="row.detail">{{ row.detail || "—" }}</span>
        </template>
      </el-table-column>
      <el-table-column label="操作" width="72" align="center">
        <template #default="{ row }">
          <el-button link type="danger" size="small" @click.stop="removeRow(row)">删除</el-button>
        </template>
      </el-table-column>
      <template #empty>
        <div class="rename-empty">
          <el-icon :size="32"><MagicStick /></el-icon>
          <p>这个目录里没有可识别的 PDF、XML 或图片</p>
          <span>换一个目录，或先放入报销文件。</span>
        </div>
      </template>
    </el-table>

    <p class="rename-note">
      只改文件名，不删除文件；同名时会自动追加序号。图片 OCR 只用于判断类型，识别不准的可在预览里手动改。
    </p>

    <template #footer>
      <el-button @click="emit('update:modelValue', false)">关闭</el-button>
      <el-button type="primary" :loading="applying" :disabled="!selectedCount" @click="apply">
        应用改名（{{ selectedCount }}）
      </el-button>
    </template>
  </el-dialog>

  <PreviewDialog v-model="previewOpen" :path="previewPath" />
</template>

<style scoped>
.rename-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
}

.rename-summary {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-dim);
}

.rename-icon {
  color: var(--accent);
}

.rename-count {
  font-size: 12px;
  color: var(--text-faint);
}

.rename-error {
  margin: 18px 0;
  padding: 12px;
  border-radius: var(--radius-sm);
  color: var(--danger);
  background: var(--danger-weak);
  font-size: 12.5px;
}

.old-name {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.name-link {
  max-width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--accent);
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.name-link:hover {
  text-decoration: underline;
}

.name-edit-row {
  display: flex;
  align-items: center;
  gap: 4px;
}

.name-edit-input {
  flex: 1;
  min-width: 0;
}

.name-ext {
  flex: 0 0 auto;
  font-size: 12px;
  color: var(--text-faint);
}

.detail-text {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
  color: var(--text-faint);
}

.rename-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 36px 0;
  color: var(--text-faint);
}

.rename-empty p {
  margin: 0;
  color: var(--text-dim);
  font-size: 13px;
}

.rename-empty span {
  font-size: 11.5px;
}

.rename-note {
  margin: 10px 0 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--text-faint);
}
</style>
