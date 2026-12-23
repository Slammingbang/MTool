import { createRouter, createWebHashHistory } from "vue-router";
import { activeModules, firstModuleId } from "../modules";

const router = createRouter({
  history: createWebHashHistory(),
  routes: [],
});

const list = activeModules();
for (const module of list) {
  router.addRoute({
    path: `/${module.id}`,
    name: module.id,
    component: module.component,
  });
}

router.addRoute({ path: "/", redirect: `/${firstModuleId()}` });
router.addRoute({ path: "/:pathMatch(.*)*", redirect: `/${firstModuleId()}` });

export default router;
