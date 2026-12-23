<script setup lang="ts">
import { computed } from "vue";
import { Document } from "@element-plus/icons-vue";
import type { FileStatusInfo, PdfItem } from "../api";
import { formatBytes, formatTime } from "../../../lib/format";

const props = defineProps<{
  files: PdfItem[];
  selected: string[];
  excluded: string[];
  statuses: Record<string, FileStatusInfo>;
  loading?: boolean;
}>();

const emit = defineEmits<{
  toggle: [path: string];
  setSelected: [path: string, value: boolean];
  setAll: [value: boolean];
  openFile: [path: string];
}>();

const selectable = computed(() => props.files.filter((file) => !props.excluded.includes(file.name)));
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
  if (props.excluded.includes(row.name)) classes.push("row-excluded");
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
    element-loading-text="正在扫描 PDF…"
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
    <el-table-column label="文件名" min-width="260">
      <template #default="{ row }">
        <div class="file-cell">
          <span class="file-icon"><el-icon :size="15"><Document /></el-icon></span>
          <span class="file-name" :title="row.path">{{ row.name }}</span>
        </div>
      </template>
    </el-table-column>
    <el-table-column label="页数" width="78" align="right">
      <template #default="{ row }">
        <span class="mono">{{ row.pages === null ? "—" : row.pages }}</span>
      </template>
    </el-table-column>
    <el-table-column label="大小" width="96" align="right">
      <template #default="{ row }">
        <span class="muted mono">{{ formatBytes(row.size) }}</span>
      </template>
    </el-table-column>
    <el-table-column label="修改时间" width="150">
      <template #default="{ row }">
        <span class="muted mono">{{ formatTime(row.mtime) }}</span>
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
    <el-table-column label="操作" width="70" align="center">
      <template #default="{ row }">
        <el-button
          link
          type="primary"
          size="small"
          @click.stop="emit('openFile', row.path)"
        >
          打开
        </el-button>
      </template>
    </el-table-column>
    <template #empty>
      <div class="table-empty">
        <el-icon :size="34"><Document /></el-icon>
        <p>这个文件夹里没有 PDF 文件</p>
        <span class="faint">换一个文件夹试试，或把 PDF 放进该目录后重新扫描</span>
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
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

:deep(.row-excluded) {
  opacity: 0.45;
}

:deep(.row-excluded:hover) {
  opacity: 0.7;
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
