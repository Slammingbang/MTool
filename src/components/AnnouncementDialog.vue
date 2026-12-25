<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Bell } from "@element-plus/icons-vue";
import { announcementReleases } from "../lib/announcements";
import { normalizeVersion } from "../lib/update";

const props = defineProps<{
  modelValue: boolean;
  currentVersion: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
}>();

const expanded = ref<string[]>([]);
const current = computed(() => normalizeVersion(props.currentVersion));

watch(
  () => props.modelValue,
  (open) => {
    if (open) {
      expanded.value = announcementReleases[0] ? [announcementReleases[0].version] : [];
    }
  },
);
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="公告"
    width="680px"
    align-center
    class="announcement-dialog"
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="announcement-body">
      <div class="announcement-intro">
        <span class="announcement-icon"><el-icon :size="18"><Bell /></el-icon></span>
        <div class="announcement-intro-text">
          <b>版本更新记录</b>
          <p>内容来自项目根目录 CHANGELOG.md，按版本倒序展示，离线也能查看。</p>
        </div>
        <span class="current-version mono">当前 v{{ current }}</span>
      </div>

      <el-empty v-if="!announcementReleases.length" description="还没有更新记录" :image-size="72" />

      <el-collapse v-else v-model="expanded" class="release-list">
        <el-collapse-item v-for="(item, index) in announcementReleases" :key="item.version" :name="item.version">
          <template #title>
            <div class="release-head">
              <span class="release-version">v{{ item.version }}</span>
              <span v-if="item.date" class="release-date">{{ item.date }}</span>
              <el-tag v-if="index === 0" size="small" type="success" effect="plain">最新</el-tag>
              <el-tag v-if="item.version === current" size="small" type="info" effect="plain">当前版本</el-tag>
              <span v-if="item.summary" class="release-summary">{{ item.summary }}</span>
            </div>
          </template>

          <div class="release-body">
            <section v-for="section in item.sections" :key="section.title" class="release-section">
              <h4>{{ section.title }}</h4>
              <ul>
                <li v-for="line in section.items" :key="line">{{ line }}</li>
              </ul>
            </section>
          </div>
        </el-collapse-item>
      </el-collapse>
    </div>

    <template #footer>
      <el-button type="primary" @click="emit('update:modelValue', false)">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.announcement-body {
  min-height: 120px;
}

.announcement-intro {
  display: flex;
  align-items: center;
  gap: 11px;
  padding: 2px 2px 14px;
}

.announcement-icon {
  width: 34px;
  height: 34px;
  flex: none;
  border-radius: 10px;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--accent-weak);
}

.announcement-intro-text {
  flex: 1;
  min-width: 0;
}

.announcement-intro-text b {
  font-size: 13.5px;
}

.announcement-intro-text p {
  margin: 3px 0 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--text-faint);
}

.current-version {
  flex: none;
  padding: 4px 8px;
  border-radius: 7px;
  border: 1px solid var(--line);
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
  color: var(--text-dim);
  font-size: 11.5px;
}

.release-list {
  max-height: 60vh;
  overflow: auto;
  padding-right: 6px;
  border-top: 1px solid var(--line);
  border-bottom: 0;
}

.release-list :deep(.el-collapse-item__header) {
  height: auto;
  min-height: 46px;
  padding: 8px 2px;
  background: transparent;
  border-bottom: 1px solid var(--line);
}

.release-list :deep(.el-collapse-item__wrap) {
  background: transparent;
  border-bottom: 1px solid var(--line);
}

.release-list :deep(.el-collapse-item__content) {
  padding: 0 0 14px;
}

.release-head {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  padding-right: 10px;
}

.release-version {
  font-size: 13.5px;
  font-weight: 700;
  color: var(--text);
}

.release-date {
  font-size: 11.5px;
  color: var(--text-faint);
}

.release-summary {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-dim);
}

.release-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 4px 4px 0;
}

.release-section h4 {
  margin: 0 0 6px;
  font-size: 12.5px;
  font-weight: 650;
  color: var(--text);
}

.release-section ul {
  margin: 0;
  padding-left: 18px;
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.8;
}

.release-section li + li {
  margin-top: 2px;
}

.release-section li::marker {
  color: var(--accent);
}
</style>
