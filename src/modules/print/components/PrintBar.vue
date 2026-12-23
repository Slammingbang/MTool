<script setup lang="ts">
import { computed } from "vue";
import { Printer, Refresh, WarningFilled } from "@element-plus/icons-vue";
import type { DuplexMode } from "../../../lib/config";
import type { PrinterInfo, PrintProgress } from "../api";

const props = defineProps<{
  printers: PrinterInfo[];
  printer: string;
  copies: number;
  duplex: DuplexMode;
  printing: boolean;
  progress: PrintProgress;
  progressPercent: number;
  selectedCount: number;
  engineAvailable: boolean;
  supportsDuplex: boolean;
  printerInfo?: PrinterInfo;
}>();

const emit = defineEmits<{
  "update:printer": [value: string];
  "update:copies": [value: number];
  "update:duplex": [value: DuplexMode];
  refresh: [];
  print: [];
}>();

const duplexOptions: { label: string; value: DuplexMode }[] = [
  { label: "单面", value: "simplex" },
  { label: "双面（长边翻转）", value: "duplexlong" },
  { label: "双面（短边翻转）", value: "duplexshort" },
];

const printerState = computed(() => {
  const info = props.printerInfo;
  if (!info) return null;
  if (info.status && info.status !== "正常") return { text: info.status, type: "warning" as const };
  return { text: "就绪", type: "success" as const };
});

const printLabel = computed(() => {
  if (props.printing) {
    return `打印中 ${props.progress.index}/${props.progress.total}`;
  }
  return `打印（${props.selectedCount}）`;
});
</script>

<template>
  <section class="print-bar card">
    <div class="pb-row">
      <div class="field printer-field">
        <span class="field-label">打印机</span>
        <el-select
          :model-value="printer"
          :disabled="printing || !engineAvailable"
          filterable
          placeholder="选择打印机"
          class="printer-select"
          @update:model-value="(value: string) => emit('update:printer', value)"
        >
          <el-option v-for="item in printers" :key="item.name" :label="item.name" :value="item.name">
            <div class="printer-option">
              <span>{{ item.name }}</span>
              <span v-if="item.isDefault" class="default-badge">默认</span>
            </div>
          </el-option>
        </el-select>
        <el-tooltip content="重新枚举打印机" placement="top">
          <el-button :icon="Refresh" circle plain :disabled="printing" @click="emit('refresh')" />
        </el-tooltip>
      </div>

      <div class="field">
        <span class="field-label">份数</span>
        <el-input-number
          :model-value="copies"
          :min="1"
          :max="99"
          :disabled="printing || !engineAvailable"
          controls-position="right"
          class="copies-input"
          @update:model-value="(value: number | undefined) => emit('update:copies', value ?? 1)"
        />
      </div>

      <div class="field">
        <span class="field-label">单双面</span>
        <el-select
          :model-value="duplex"
          :disabled="printing || !supportsDuplex || !engineAvailable"
          class="duplex-select"
          @update:model-value="(value: DuplexMode) => emit('update:duplex', value)"
        >
          <el-option
            v-for="item in duplexOptions"
            :key="item.value"
            :label="item.label"
            :value="item.value"
          />
        </el-select>
      </div>

      <div class="spacer" />

      <div v-if="printerState" class="printer-state">
        <el-tag :type="printerState.type" size="small" effect="plain" round>
          {{ printerState.text }}
        </el-tag>
      </div>

      <el-button
        type="primary"
        size="large"
        class="print-btn"
        :icon="Printer"
        :loading="printing"
        :disabled="printing || selectedCount === 0 || !printer"
        @click="emit('print')"
      >
        {{ printLabel }}
      </el-button>
    </div>

    <div v-if="printing" class="pb-progress">
      <el-progress :percentage="progressPercent" :stroke-width="6" :show-text="false" />
      <span class="progress-text">
        正在打印 <b>{{ progress.name || "…" }}</b>
      </span>
    </div>

    <div v-if="!engineAvailable" class="pb-note warn">
      <el-icon :size="14"><WarningFilled /></el-icon>
      <span>未找到内置打印引擎（SumatraPDF），将退回系统默认打印机，仅支持 1 份单面。</span>
    </div>
    <div v-else-if="!printers.length" class="pb-note warn">
      <el-icon :size="14"><WarningFilled /></el-icon>
      <span>没有检测到打印机，请检查打印机连接后点击刷新。</span>
    </div>
  </section>
</template>

<style scoped>
.print-bar {
  flex: 0 0 auto;
  padding: 13px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.pb-row {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: nowrap;
}

.field {
  display: flex;
  align-items: center;
  gap: 7px;
}

.field-label {
  font-size: 12px;
  color: var(--text-dim);
  white-space: nowrap;
}

.printer-field {
  min-width: 0;
}

.printer-select {
  width: 210px;
}

.printer-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.default-badge {
  font-size: 10px;
  color: var(--accent);
  background: var(--accent-weak);
  border-radius: 10px;
  padding: 1px 6px;
}

.copies-input {
  width: 86px;
}

.duplex-select {
  width: 150px;
}

.print-btn {
  min-width: 120px;
  height: 36px;
  border-radius: 10px;
  font-size: 13px;
  font-weight: 600;
}

@media (max-width: 1100px) {
  .pb-row {
    flex-wrap: wrap;
  }
}

.printer-state {
  margin-right: 2px;
}

.pb-progress {
  display: flex;
  align-items: center;
  gap: 12px;
}

.pb-progress :deep(.el-progress) {
  flex: 1;
}

.progress-text {
  font-size: 12px;
  color: var(--text-dim);
  white-space: nowrap;
  max-width: 320px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pb-note {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  border-radius: 8px;
  padding: 6px 10px;
}

.pb-note.warn {
  color: var(--warn);
  background: var(--warn-weak);
}
</style>
