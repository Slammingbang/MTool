<script setup lang="ts">
import { Delete, FolderOpened, TopRight, View } from "@element-plus/icons-vue";
import { basename, formatBytes } from "../../../lib/format";

interface ConvertFileItem {
  path: string;
  name: string;
  size: number;
  status: "idle" | "running" | "done" | "fail";
  reason: string;
  outputs: string[];
}

const props = defineProps<{
  files: ConvertFileItem[];
  running: boolean;
  merge: boolean;
}>();

const emit = defineEmits<{
  (event: "remove", path: string): void;
  (event: "preview", path: string): void;
  (event: "open", path: string): void;
  (event: "open-folder", path: string): void;
}>();

function statusText(status: ConvertFileItem["status"]): string {
  if (status === "running") return "转换中";
  if (status === "done") return "已完成";
  if (status === "fail") return "失败";
  return "待转换";
}

function statusType(status: ConvertFileItem["status"]): "warning" | "success" | "danger" | "info" {
  if (status === "running") return "warning";
  if (status === "done") return "success";
  if (status === "fail") return "danger";
  return "info";
}

function extOf(name: string): string {
  const match = /\.([^.]+)$/.exec(name);
  return match ? match[1].toUpperCase() : "FILE";
}

function remove(path: string) {
  if (props.running) return;
  emit("remove", path);
}
</script>

<template>
  <el-table :data="props.files" row-key="path" height="100%" class="convert-table">
    <el-table-column label="文件" min-width="280">
      <template #default="{ row }">
        <div class="file-cell">
          <span class="file-badge">{{ extOf(row.name) }}</span>
          <div class="file-meta">
            <el-tooltip :content="`预览：${row.path}`" placement="top" :show-after="400">
              <span class="file-name link" @click="emit('preview', row.path)">{{ row.name }}</span>
            </el-tooltip>
            <span class="file-sub">{{ basename(row.path) === row.name ? "" : row.path }}</span>
          </div>
        </div>
      </template>
    </el-table-column>
    <el-table-column label="大小" width="110">
      <template #default="{ row }">
        <span class="muted">{{ formatBytes(row.size) }}</span>
      </template>
    </el-table-column>
    <el-table-column label="状态" width="120">
      <template #default="{ row }">
        <el-tag :type="statusType(row.status)" effect="light" size="small" round>
          {{ statusText(row.status) }}
        </el-tag>
      </template>
    </el-table-column>
    <el-table-column label="结果" min-width="220">
      <template #default="{ row }">
        <div v-if="row.status === 'done' && row.outputs.length" class="result-cell">
          <template v-if="row.outputs.length === 1">
            <el-tooltip :content="`预览：${row.outputs[0]}`" placement="top" :show-after="400">
              <el-button link type="primary" :icon="View" @click="emit('preview', row.outputs[0])">
                {{ basename(row.outputs[0]) }}
              </el-button>
            </el-tooltip>
            <el-tooltip content="用系统程序打开" placement="top">
              <el-button circle text :icon="TopRight" @click="emit('open', row.outputs[0])" />
            </el-tooltip>
          </template>
          <el-button
            v-else
            link
            type="primary"
            :icon="FolderOpened"
            @click="emit('open-folder', row.outputs[0])"
          >
            {{ row.outputs.length }} 个文件
          </el-button>
        </div>
        <span v-else-if="row.status === 'fail'" class="fail-reason" :title="row.reason">
          {{ row.reason || "转换失败" }}
        </span>
        <span v-else class="muted">—</span>
      </template>
    </el-table-column>
    <el-table-column label="" width="64" align="right">
      <template #default="{ row }">
        <el-tooltip
          :content="row.outputs.length ? '删除该行转换出的成品（移到回收站）' : '从列表移除'"
          placement="top"
        >
          <el-button
            circle
            text
            :icon="Delete"
            :disabled="props.running"
            @click="remove(row.path)"
          />
        </el-tooltip>
      </template>
    </el-table-column>
  </el-table>
</template>

<style scoped>
.convert-table {
  background: transparent;
}

.file-cell {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.file-badge {
  flex: 0 0 auto;
  min-width: 40px;
  padding: 2px 6px;
  border-radius: 6px;
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.03em;
  text-align: center;
  color: var(--accent);
  background: var(--accent-weak);
}

.file-meta {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.3;
}

.file-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text);
}

.file-name.link {
  cursor: pointer;
}

.file-name.link:hover {
  color: var(--accent);
  text-decoration: underline;
}

.file-sub {
  font-size: 11px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.result-cell {
  display: flex;
  align-items: center;
  gap: 2px;
  min-width: 0;
}

.result-cell :deep(.el-button > span) {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.result-cell :deep(.el-button:first-child) {
  max-width: 100%;
}

.fail-reason {
  color: var(--danger);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  display: inline-block;
  max-width: 100%;
}
</style>
