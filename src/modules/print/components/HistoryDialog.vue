<script setup lang="ts">
import { ref } from "vue";
import {
  ArrowDown,
  ArrowRight,
  CircleCheckFilled,
  CircleCloseFilled,
  Clock,
  Delete,
  FolderOpened,
  Refresh,
} from "@element-plus/icons-vue";
import type { PrintHistoryEntry } from "../api";
import { formatTime } from "../../../lib/format";

defineProps<{
  modelValue: boolean;
  entries: PrintHistoryEntry[];
  loading?: boolean;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
  refresh: [];
  openFolder: [];
  clear: [];
}>();

const expanded = ref<string[]>([]);

const duplexLabels: Record<string, string> = {
  simplex: "单面",
  duplexlong: "双面（长边）",
  duplexshort: "双面（短边）",
};

function entryKey(entry: PrintHistoryEntry): string {
  return `${entry.time}-${entry.finishedAtMs ?? 0}`;
}

function toggle(entry: PrintHistoryEntry) {
  const key = entryKey(entry);
  if (expanded.value.includes(key)) {
    expanded.value = expanded.value.filter((item) => item !== key);
  } else {
    expanded.value = [...expanded.value, key];
  }
}

function entryTime(entry: PrintHistoryEntry): string {
  const parsed = Date.parse(entry.time);
  return Number.isFinite(parsed) ? formatTime(parsed) : entry.time;
}
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="打印日志"
    width="760px"
    align-center
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="history-toolbar">
      <span class="history-count">最近 {{ entries.length }} 次打印</span>
      <span class="spacer" />
      <el-button size="small" plain :icon="FolderOpened" @click="emit('openFolder')">打开日志目录</el-button>
      <el-button size="small" :icon="Refresh" :loading="loading" @click="emit('refresh')">刷新</el-button>
      <el-button size="small" type="danger" plain :icon="Delete" @click="emit('clear')">清空日志</el-button>
    </div>

    <div v-if="!entries.length" class="history-empty">
      <el-icon :size="36"><Clock /></el-icon>
      <p>还没有打印记录</p>
      <span>完成一次打印后，这里会记录每个文件的结果。</span>
    </div>

    <div v-else class="history-list">
      <div v-for="entry in entries" :key="entryKey(entry)" class="history-item">
        <button class="history-head" @click="toggle(entry)">
          <span class="history-time mono">{{ entryTime(entry) }}</span>
          <span class="history-summary">
            <b>{{ entry.ok }}</b> / {{ entry.total }} 已提交
            <span v-if="entry.failed" class="history-failed">· {{ entry.failed }} 失败</span>
          </span>
          <el-tag :type="entry.failed ? 'danger' : 'info'" size="small" effect="light" round>
            {{ entry.failed ? "有失败" : "已提交" }}
          </el-tag>
          <span class="history-printer">{{ entry.printer }}</span>
          <span class="history-meta">{{ entry.copies }} 份 · {{ duplexLabels[entry.duplex] ?? entry.duplex }}</span>
          <el-icon class="history-arrow" :size="14">
            <ArrowDown v-if="expanded.includes(entryKey(entry))" />
            <ArrowRight v-else />
          </el-icon>
        </button>

        <div v-if="expanded.includes(entryKey(entry))" class="history-detail">
          <div v-if="entry.files?.length" class="result-list">
            <div v-for="file in entry.files" :key="file.path" class="result-row">
              <el-icon class="result-icon" :class="file.ok ? 'ok' : 'fail'" :size="14">
                <CircleCheckFilled v-if="file.ok" />
                <CircleCloseFilled v-else />
              </el-icon>
              <span class="result-name" :title="file.path">{{ file.name }}</span>
              <span class="result-state" :class="file.ok ? 'ok' : 'fail'">
                {{ file.ok ? "已提交" : file.reason || "失败" }}
              </span>
            </div>
          </div>
          <div v-else class="result-old">这条日志来自旧版本，只有汇总信息，没有逐文件明细。</div>
          <div class="history-foot">
            <span v-if="entry.durationMs">耗时 {{ (entry.durationMs / 1000).toFixed(1) }} 秒</span>
          </div>
        </div>
      </div>
    </div>

    <p class="history-note">「已提交」表示已送入 Windows 打印队列，实际出纸取决于打印机是否在线。</p>

    <template #footer>
      <el-button type="primary" @click="emit('update:modelValue', false)">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.history-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
}

.history-count {
  font-size: 12px;
  color: var(--text-dim);
}

.history-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 44px 0 36px;
  color: var(--text-faint);
}

.history-empty p {
  margin: 0;
  font-size: 14px;
  color: var(--text-dim);
}

.history-empty span {
  font-size: 12px;
}

.history-list {
  max-height: 520px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-right: 2px;
}

.history-item {
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  overflow: hidden;
  background: var(--panel);
}

.history-head {
  width: 100%;
  border: none;
  background: transparent;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  cursor: pointer;
  text-align: left;
  color: var(--text);
}

.history-head:hover {
  background: var(--accent-weak);
}

.history-time {
  flex: 0 0 132px;
  font-size: 11.5px;
  color: var(--text-dim);
}

.history-summary {
  flex: 0 0 auto;
  font-size: 12px;
  color: var(--text-dim);
}

.history-summary b {
  color: var(--text);
  font-size: 13px;
}

.history-failed {
  color: var(--danger);
}

.history-printer {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
  color: var(--text-faint);
}

.history-meta {
  flex: 0 0 auto;
  font-size: 11.5px;
  color: var(--text-faint);
}

.history-arrow {
  color: var(--text-faint);
}

.history-detail {
  border-top: 1px solid var(--line);
  padding: 8px 12px 8px 154px;
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
}

.result-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.result-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

.result-icon.ok {
  color: var(--success);
}

.result-icon.fail {
  color: var(--danger);
}

.result-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.result-state {
  flex: 0 0 auto;
  font-size: 11.5px;
}

.result-state.ok {
  color: var(--success);
}

.result-state.fail {
  color: var(--danger);
}

.result-old {
  font-size: 12px;
  color: var(--text-faint);
}

.history-foot {
  margin-top: 6px;
  font-size: 11px;
  color: var(--text-faint);
}

.history-note {
  margin: 12px 2px 0;
  font-size: 11.5px;
  color: var(--text-faint);
}
</style>
