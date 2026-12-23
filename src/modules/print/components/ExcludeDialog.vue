<script setup lang="ts">
import { ref } from "vue";
import { Delete, Plus } from "@element-plus/icons-vue";

defineProps<{
  modelValue: boolean;
  excluded: string[];
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
  add: [name: string];
  remove: [name: string];
}>();

const input = ref("");

function add() {
  const name = input.value.trim();
  if (!name) return;
  emit("add", name);
  input.value = "";
}
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="排除清单"
    width="520px"
    align-center
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <p class="dialog-tip">
      按文件名匹配：清单内的文件扫描后自动不勾选，并标记「不打印」，仍可手动勾回。配置会持久保存。
    </p>
    <div class="add-row">
      <el-input v-model="input" placeholder="输入要排除的文件名，例如：机票-厦门-天津个人登机凭证.pdf" @keyup.enter="add" />
      <el-button type="primary" :icon="Plus" @click="add">添加</el-button>
    </div>
    <div v-if="excluded.length" class="exclude-list">
      <div v-for="name in excluded" :key="name" class="exclude-item">
        <span class="exclude-name" :title="name">{{ name }}</span>
        <el-button link type="danger" :icon="Delete" @click="emit('remove', name)">移除</el-button>
      </div>
    </div>
    <el-empty v-else description="还没有排除任何文件" :image-size="72" />
    <template #footer>
      <el-button type="primary" @click="emit('update:modelValue', false)">完成</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.dialog-tip {
  margin: 0 0 14px;
  font-size: 12.5px;
  line-height: 1.7;
  color: var(--text-dim);
}

.add-row {
  display: flex;
  gap: 8px;
  margin-bottom: 14px;
}

.exclude-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 260px;
  overflow: auto;
}

.exclude-item {
  display: flex;
  align-items: center;
  gap: 10px;
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  padding: 8px 12px;
}

.exclude-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
}
</style>
