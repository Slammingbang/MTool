<script setup lang="ts">
import { WarningFilled } from "@element-plus/icons-vue";

defineProps<{
  modelValue: boolean;
  printer: string;
  count: number;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
  confirm: [];
}>();
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="清除打印队列"
    width="460px"
    align-center
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="queue-clear-body">
      <div class="queue-clear-warning">
        <el-icon :size="20"><WarningFilled /></el-icon>
        <div>
          <b>会取消「{{ printer }}」队列中的 {{ count }} 个任务</b>
          <p>此操作不可恢复，正在打印的任务也会被取消。</p>
        </div>
      </div>
      <p class="queue-clear-hint">只清除 Windows 打印队列，不删除 PDF 文件，也不清空打印日志。</p>
    </div>
    <template #footer>
      <el-button @click="emit('update:modelValue', false)">取消</el-button>
      <el-button type="danger" @click="emit('confirm')">清除队列</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.queue-clear-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.queue-clear-warning {
  display: flex;
  gap: 10px;
  padding: 12px;
  border-radius: var(--radius-sm);
  color: var(--danger);
  background: var(--danger-weak);
}

.queue-clear-warning b {
  font-size: 13px;
}

.queue-clear-warning p {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--text-dim);
}

.queue-clear-hint {
  margin: 0;
  font-size: 11.5px;
  color: var(--text-faint);
  line-height: 1.6;
}
</style>
