<script setup lang="ts">
import { ref, watch } from "vue";
import { Bell, Link } from "@element-plus/icons-vue";
import { invoke } from "@tauri-apps/api/core";
import { localAnnouncements } from "../lib/announcements";
import { fetchLatestReleaseFromAny, type GitHubRelease } from "../lib/update";

const props = defineProps<{
  modelValue: boolean;
  repo: string;
  giteeRepo: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
}>();

const loading = ref(false);
const release = ref<GitHubRelease | null>(null);
const error = ref("");

async function load() {
  loading.value = true;
  error.value = "";
  release.value = null;
  try {
    const result = await fetchLatestReleaseFromAny(props.repo, props.giteeRepo);
    release.value = result.release;
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    loading.value = false;
  }
}

async function openRelease() {
  if (!release.value?.html_url) return;
  try {
    await invoke("app_open_url", { url: release.value.html_url });
  } catch {
    /* ignore */
  }
}

function formatDate(value?: string | null): string {
  if (!value) return "";
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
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
    title="公告"
    width="600px"
    align-center
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="announcement-body">
      <div v-if="loading" class="announcement-loading">正在读取最新公告…</div>

      <template v-else-if="release">
        <div class="announcement-head">
          <span class="announcement-icon"><el-icon :size="16"><Bell /></el-icon></span>
          <div class="announcement-title">
            <b>{{ release.name || release.tag_name }}</b>
            <span v-if="release.published_at">{{ formatDate(release.published_at) }}</span>
          </div>
          <el-button link type="primary" :icon="Link" @click="openRelease">打开发布页</el-button>
        </div>
        <div class="announcement-content">{{ release.body || "该版本没有填写更新说明。" }}</div>
      </template>

      <template v-else>
        <div v-if="error" class="announcement-offline">
          {{ repo ? `GitHub 公告暂时不可用：${error}` : "还没有配置 GitHub 仓库，下面显示内置公告。" }}
        </div>
        <div v-for="item in localAnnouncements" :key="item.version" class="announcement-item">
          <div class="announcement-head">
            <span class="announcement-icon"><el-icon :size="16"><Bell /></el-icon></span>
            <div class="announcement-title">
              <b>{{ item.title }}</b>
              <span>v{{ item.version }} · {{ item.date }}</span>
            </div>
          </div>
          <div class="announcement-content">{{ item.content }}</div>
        </div>
      </template>
    </div>

    <template #footer>
      <el-button type="primary" @click="emit('update:modelValue', false)">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.announcement-body {
  min-height: 100px;
}

.announcement-loading {
  padding: 20px 0;
  font-size: 13px;
  color: var(--text-dim);
}

.announcement-item + .announcement-item {
  border-top: 1px solid var(--line);
  margin-top: 14px;
  padding-top: 14px;
}

.announcement-head {
  display: flex;
  align-items: center;
  gap: 9px;
}

.announcement-icon {
  width: 28px;
  height: 28px;
  border-radius: 8px;
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--accent-weak);
}

.announcement-title {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.announcement-title b {
  font-size: 13.5px;
}

.announcement-title span {
  font-size: 11.5px;
  color: var(--text-faint);
}

.announcement-content {
  margin-top: 10px;
  padding: 12px 14px;
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
  color: var(--text-dim);
  font-size: 12.5px;
  line-height: 1.8;
  white-space: pre-wrap;
  max-height: 340px;
  overflow: auto;
}

.announcement-offline {
  margin-bottom: 12px;
  padding: 8px 10px;
  border-radius: 8px;
  color: var(--warn);
  background: var(--warn-weak);
  font-size: 11.5px;
}
</style>
