<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ElMessage, ElMessageBox } from "element-plus";
import { MagicStick, Refresh } from "@element-plus/icons-vue";
import { renameApply, renameScan, type RenameItem } from "../api";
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
  try {
    items.value = await renameScan(props.dir);
    selected.value = [];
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
        <span>识别 PDF、XML 和图片；图片使用 Windows 自带 OCR</span>
      </div>
      <span class="spacer" />
      <span class="rename-count">已选 {{ selectedCount }} / {{ selectableCount }}</span>
      <el-button size="small" :icon="Refresh" :loading="loading" @click="load">重新识别</el-button>
    </div>

    <div v-if="loadError" class="rename-error">{{ loadError }}</div>

    <el-table
      v-else
      :data="items"
      row-key="oldPath"
      height="480"
      v-loading="loading"
      element-loading-text="正在识别文件…"
      @selection-change="onSelectionChange"
    >
      <el-table-column type="selection" width="46" :selectable="canSelect" />
      <el-table-column label="原文件名" min-width="220">
        <template #default="{ row }">
          <button type="button" class="old-name name-link" :title="row.oldPath" @click="openPreview(row.oldPath)">
            {{ row.oldName }}
          </button>
        </template>
      </el-table-column>
      <el-table-column label="类型" width="105">
        <template #default="{ row }">
          <el-tag size="small" effect="light" round>{{ row.kind }}</el-tag>
        </template>
      </el-table-column>
      <el-table-column label="新文件名" min-width="360">
        <template #default="{ row }">
          <el-input
            v-model="row.newName"
            size="small"
            :disabled="row.status === 'duplicate'"
            :placeholder="row.status === 'manual' ? '请输入新文件名' : ''"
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
