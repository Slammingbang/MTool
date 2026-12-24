<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { ElMessage } from "element-plus";
import { Link, Refresh, WarningFilled } from "@element-plus/icons-vue";
import { checkUpdate, type UpdateInfo } from "../lib/update";

const props = defineProps<{
  modelValue: boolean;
  currentVersion: string;
  repo: string;
  giteeRepo: string;
}>();

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
}>();

const loading = ref(false);
const info = ref<UpdateInfo | null>(null);
const error = ref("");

const downloadAsset = computed(() =>
  info.value?.release.assets?.find((asset) => /\.exe$/i.test(asset.name)),
);

async function runCheck() {
  loading.value = true;
  error.value = "";
  info.value = null;
  try {
    info.value = await checkUpdate(props.repo, props.giteeRepo, props.currentVersion);
  } catch (reason) {
    error.value = reason instanceof Error ? reason.message : String(reason);
  } finally {
    loading.value = false;
  }
}

async function openRelease() {
  if (!info.value?.release.html_url) return;
  try {
    await invoke("app_open_url", { url: info.value.release.html_url });
  } catch (reason) {
    ElMessage.error(`打开发布页失败：${String(reason)}`);
  }
}

async function downloadRelease() {
  if (!downloadAsset.value) {
    await openRelease();
    return;
  }
  try {
    await invoke("app_open_url", { url: downloadAsset.value.browser_download_url });
  } catch (reason) {
    ElMessage.error(`打开下载链接失败：${String(reason)}`);
  }
}

watch(
  () => props.modelValue,
  (open) => {
    if (open) void runCheck();
  },
);
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    title="检查更新"
    width="560px"
    align-center
    @update:model-value="(value: boolean) => emit('update:modelValue', value)"
  >
    <div class="update-body">
      <div class="version-row">
        <span class="version-label">当前版本</span>
        <span class="version-value mono">v{{ currentVersion }}</span>
      </div>
      <div v-if="loading" class="checking">
        <el-icon class="spin" :size="18"><Refresh /></el-icon>
        <span>正在从 GitHub 检查更新…</span>
      </div>

      <template v-else-if="info">
        <div class="version-row">
          <span class="version-label">最新版本</span>
          <span class="version-value mono">v{{ info.latestVersion }}</span>
        </div>
        <div class="result-banner" :class="{ available: info.hasUpdate }">
          <el-icon :size="18"><Link v-if="info.hasUpdate" /><WarningFilled v-else /></el-icon>
          <span v-if="info.hasUpdate">发现新版本，可下载更新。</span>
          <span v-else>当前已经是最新版本。</span>
          <span class="result-source">来源：{{ info.source === "gitee" ? "Gitee 镜像" : "GitHub" }}</span>
        </div>
        <div v-if="info.release.body" class="release-notes">
          <div class="notes-title">{{ info.release.name || info.release.tag_name }}</div>
          <div class="notes-body">{{ info.release.body }}</div>
        </div>
        <div v-if="info.hasUpdate" class="release-actions">
          <el-button v-if="downloadAsset" type="primary" :icon="Link" @click="downloadRelease">
            下载安装包
          </el-button>
          <el-button v-else type="primary" :icon="Link" @click="openRelease">打开发布页</el-button>
        </div>
      </template>

      <div v-else class="error-box">
        <el-icon :size="18"><WarningFilled /></el-icon>
        <div>
          <p>{{ error || "检查更新失败" }}</p>
          <p class="error-hint">检查更新需要在设置中配置 GitHub 仓库，并确保仓库已发布 Release。</p>
        </div>
      </div>
    </div>

    <template #footer>
      <el-button :loading="loading" :icon="Refresh" @click="runCheck">重新检查</el-button>
      <el-button type="primary" @click="emit('update:modelValue', false)">关闭</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.update-body {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.version-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 13px;
  color: var(--text-dim);
}

.version-value {
  color: var(--text);
  font-size: 13px;
}

.checking {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 18px 12px;
  color: var(--text-dim);
  font-size: 13px;
}

.spin {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

.result-banner {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-radius: 9px;
  font-size: 12.5px;
  color: var(--text-dim);
  background: var(--bg);
}

.result-banner.available {
  color: var(--accent);
  background: var(--accent-weak);
}

.result-source {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-faint);
}

.release-notes {
  border: 1px solid var(--line);
  border-radius: var(--radius-sm);
  overflow: hidden;
}

.notes-title {
  padding: 9px 12px;
  font-size: 12.5px;
  font-weight: 600;
  border-bottom: 1px solid var(--line);
  background: color-mix(in srgb, var(--bg) 55%, var(--panel));
}

.notes-body {
  max-height: 230px;
  overflow: auto;
  padding: 10px 12px;
  font-size: 12px;
  line-height: 1.7;
  color: var(--text-dim);
  white-space: pre-wrap;
}

.release-actions {
  display: flex;
  justify-content: flex-end;
}

.error-box {
  display: flex;
  gap: 9px;
  padding: 12px;
  border-radius: 9px;
  color: var(--danger);
  background: var(--danger-weak);
  font-size: 12.5px;
}

.error-box p {
  margin: 0;
}

.error-hint {
  margin-top: 5px !important;
  color: var(--text-faint);
  font-size: 11.5px;
}
</style>
