export interface ToolModule {
  id: string;
  name: string;
  icon: string;
  order: number;
  component: () => Promise<unknown>;
  enabled?: boolean;
}

export const modules: ToolModule[] = [
  {
    id: "print",
    name: "打印中心",
    icon: "Printer",
    order: 10,
    component: () => import("./print/PrintView.vue"),
  },
  {
    id: "convert",
    name: "文件转换",
    icon: "DocumentCopy",
    order: 20,
    component: () => import("./convert/ConvertView.vue"),
  },
  {
    id: "settings",
    name: "设置",
    icon: "Setting",
    order: 90,
    component: () => import("./settings/SettingsView.vue"),
  },
];

export function activeModules(): ToolModule[] {
  return modules.filter((m) => m.enabled !== false).sort((a, b) => a.order - b.order);
}

export function findModule(id: string): ToolModule | undefined {
  return activeModules().find((m) => m.id === id);
}

export function firstModuleId(): string {
  return activeModules()[0]?.id ?? "print";
}
