<script setup lang="ts">
defineProps<{
  modelValue: boolean;
  fileCount: number;
  pageCount: number;
  copies: number;
  duplexLabel: string;
  printer: string;
  engineAvailable: boolean;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
  confirm: [];
}>();
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="确认打印"
    width="460px"
    align-center
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="confirm-body">
      <div class="confirm-hero">
        <span class="hero-number">{{ fileCount }}</span>
        <span class="hero-label">个文件</span>
        <span class="hero-divider" />
        <span class="hero-number">{{ pageCount }}</span>
        <span class="hero-label">页</span>
      </div>
      <div class="confirm-rows">
        <div class="confirm-row">
          <span>份数</span>
          <b>{{ copies }} 份</b>
        </div>
        <div class="confirm-row">
          <span>单双面</span>
          <b>{{ duplexLabel }}</b>
        </div>
        <div class="confirm-row">
          <span>打印机</span>
          <b class="printer-name">{{ printer }}</b>
        </div>
      </div>
      <p v-if="!engineAvailable" class="confirm-warn">
        当前没有内置打印引擎，实际只能使用默认打印机、1 份、单面。
      </p>
      <p class="confirm-note">文件将逐个送入打印队列，前一个完成后再发送下一个。</p>
    </div>
    <template #footer>
      <el-button @click="emit('update:modelValue', false)">取消</el-button>
      <el-button type="primary" @click="emit('confirm')">开始打印</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.confirm-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.confirm-hero {
  display: flex;
  align-items: baseline;
  gap: 6px;
  padding: 14px 18px;
  background: var(--accent-weak);
  border-radius: var(--radius);
}

.hero-number {
  font-size: 26px;
  font-weight: 700;
  color: var(--accent);
  line-height: 1;
}

.hero-label {
  font-size: 12px;
  color: var(--text-dim);
}

.hero-divider {
  width: 1px;
  height: 18px;
  background: color-mix(in srgb, var(--accent) 30%, transparent);
  margin: 0 10px;
  align-self: center;
}

.confirm-rows {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 0 2px;
}

.confirm-row {
  display: flex;
  justify-content: space-between;
  font-size: 13px;
  color: var(--text-dim);
}

.confirm-row b {
  color: var(--text);
  font-weight: 600;
}

.printer-name {
  max-width: 280px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.confirm-warn {
  margin: 0;
  font-size: 12px;
  color: var(--warn);
  background: var(--warn-weak);
  padding: 8px 10px;
  border-radius: 8px;
}

.confirm-note {
  margin: 0;
  font-size: 12px;
  color: var(--text-faint);
}
</style>
