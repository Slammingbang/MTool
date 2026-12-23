<script setup lang="ts">
import { computed, onMounted, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import zhCn from "element-plus/es/locale/lang/zh-cn";
import TitleBar from "./components/TitleBar.vue";
import Sidebar from "./components/Sidebar.vue";
import { useAppStore } from "./stores/app";
import { findModule, firstModuleId } from "./modules";

const app = useAppStore();
const route = useRoute();
const router = useRouter();

const currentModule = computed(() => findModule(String(route.path.split("/")[1] ?? "")));

watch(
  () => route.path,
  (path) => {
    const id = String(path.split("/")[1] ?? "");
    if (findModule(id)) app.setLastModule(id);
    const name = findModule(id)?.name;
    document.title = name ? `个人工具箱 · ${name}` : "个人工具箱";
  },
  { immediate: true },
);

onMounted(async () => {
  await app.init();
  const last = app.config.ui.lastModule;
  if (last && findModule(last) && route.path === `/${firstModuleId()}`) {
    await router.replace(`/${last}`);
  }
});
</script>

<template>
  <el-config-provider :locale="zhCn">
    <div class="app-shell">
      <TitleBar :module-name="currentModule?.name ?? ''" />
      <div class="app-body">
        <Sidebar />
        <main class="app-main">
          <router-view v-slot="{ Component }">
            <transition name="fade" mode="out-in">
              <component :is="Component" />
            </transition>
          </router-view>
        </main>
      </div>
    </div>
  </el-config-provider>
</template>
