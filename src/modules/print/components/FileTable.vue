<script setup lang="ts">
import { computed } from "vue";
import { Document } from "@element-plus/icons-vue";
import type { FileStatusInfo, PdfItem } from "../api";

const props = defineProps<{
  files: PdfItem[];
  selected: string[];
  amounts: Record<string, number | null>;
  statuses: Record<string, FileStatusInfo>;
  loading?: boolean;
}>();

const emit = defineEmits<{
  toggle: [path: string];
  setSelected: [path: string, value: boolean];
  setAll: [value: boolean];
  previewFile: [path: string];
  updateAmount: [path: string, value: number | null];
  deleteFile: [path: string];
}>();

function onAmountChange(path: string, event: Event) {
  const raw = (event.target as HTMLInputElement).value.trim();
  const value = raw === "" ? null : Number(raw);
  emit("updateAmount", path, value !== null && Number.isFinite(value) ? value : null);
}

const selectable = computed(() => props.files);
const checkedCount = computed(
  () => selectable.value.filter((file) => props.selected.includes(file.path)).length,
);
const allChecked = computed(
  () => selectable.value.length > 0 && checkedCount.value === selectable.value.length,
);
const indeterminate = computed(
  () => checkedCount.value > 0 && checkedCount.value < selectable.value.length,
);

function rowClass({ row }: { row: PdfItem }): string {
  const classes: string[] = [];
  if (props.statuses[row.path]?.key === "failed") classes.push("row-failed");
  return classes.join(" ");
}
</script>

<template>
  <el-table
    :data="files"
    row-key="path"
    height="100%"
    :row-class-name="rowClass"
    v-loading="loading"
    element-loading-text="正在读取文件列表…"
    @row-click="(row: PdfItem) => emit('toggle', row.path)"
  >
    <el-table-column width="46" align="center">
      <template #header>
        <el-checkbox
          :model-value="allChecked"
          :indeterminate="indeterminate"
          @change="(value: string | number | boolean) => emit('setAll', Boolean(value))"
        />
      </template>
      <template #default="{ row }">
        <el-checkbox
          :model-value="selected.includes(row.path)"
          @click.stop
          @change="(value: string | number | boolean) => emit('setSelected', row.path, Boolean(value))"
        />
      </template>
    </el-table-column>
    <el-table-column label="文件名" min-width="420">
      <template #default="{ row }">
        <div class="file-cell">
          <span class="file-icon"><el-icon :size="15"><Document /></el-icon></span>
          <button type="button" class="file-name name-link" :title="row.path" @click.stop="emit('previewFile', row.path)">
            {{ row.name }}
          </button>
        </div>
      </template>
    </el-table-column>
    <el-table-column label="金额" width="120" align="right">
      <template #default="{ row }">
        <div class="amount-cell" @click.stop>
          <span class="amount-prefix">¥</span>
          <input
            class="amount-input"
            type="number"
            min="0"
            step="0.01"
            :value="amounts[row.path] ?? ''"
            placeholder="未识别"
            @change="onAmountChange(row.path, $event)"
          />
        </div>
      </template>
    </el-table-column>
    <el-table-column label="状态" width="100" align="center">
      <template #default="{ row }">
        <el-tag
          v-if="statuses[row.path]"
          :type="statuses[row.path].type"
          size="small"
          effect="light"
          round
        >
          {{ statuses[row.path].text }}
        </el-tag>
        <span v-else class="muted">—</span>
      </template>
    </el-table-column>
    <el-table-column label="操作" width="72" align="center">
      <template #default="{ row }">
        <el-button link type="danger" size="small" @click.stop="emit('deleteFile', row.path)">删除</el-button>
      </template>
    </el-table-column>
    <template #empty>
      <div class="table-empty">
        <el-icon :size="34"><Document /></el-icon>
        <p>这个文件夹里没有可管理的文件</p>
        <span class="faint">支持 PDF、OFD、XML、JPG、JPEG、PNG；换一个文件夹试试</span>
      </div>
    </template>
  </el-table>
</template>

<style scoped>
.file-cell {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
}

.file-icon {
  width: 26px;
  height: 26px;
  flex: 0 0 26px;
  border-radius: 7px;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--accent-weak);
}

.file-name {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  text-align: left;
  white-space: normal;
  word-break: break-all;
  line-height: 1.45;
  cursor: pointer;
}

.file-name:hover {
  color: var(--accent);
  text-decoration: underline;
}

.amount-cell {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 2px;
}

.amount-prefix {
  color: var(--text-faint);
  font-size: 12px;
}

.amount-input {
  width: 96px;
  padding: 3px 4px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: 12px;
  text-align: right;
  outline: none;
}

.amount-input:hover {
  border-color: var(--line);
}

.amount-input:focus {
  border-color: var(--accent);
  background: var(--panel);
}

.amount-input::-webkit-inner-spin-button,
.amount-input::-webkit-outer-spin-button {
  margin: 0;
  appearance: none;
}

:deep(.row-failed td) {
  background: var(--danger-weak) !important;
}

.table-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 46px 0;
  color: var(--text-faint);
}

.table-empty p {
  margin: 0;
  font-size: 13.5px;
  color: var(--text-dim);
}
</style>
