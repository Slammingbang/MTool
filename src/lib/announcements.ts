export interface Announcement {
  version: string;
  date: string;
  title: string;
  content: string;
}

export const localAnnouncements: Announcement[] = [
  {
    version: "0.1.0",
    date: "2026-12-23",
    title: "反馈优化",
    content: `打印状态
- 增加「队列中」状态，任务还在 Windows 打印队列时不再显示为已打印
- 增加打印日志入口，可查看每次打印的批次和逐文件结果

设置与更新
- 设置移动到左侧栏底部
- 本地数据改为单一数据目录，支持更改目录并迁移现有数据
- 新增「检查更新」和「公告」入口，更新源可在设置中配置 GitHub 仓库`,
  },
  {
    version: "0.1.0",
    date: "2026-12-23",
    title: "首个可用版本",
    content: `打印模块
- 批量扫描文件夹内的 PDF，显示页数、大小和修改时间
- 支持排除清单、份数、单双面选择
- 逐个送打印队列，实时显示进度与失败原因
- 内置 SumatraPDF 便携版，不依赖系统 PDF 关联

基础能力
- 模块注册表驱动的工具箱外壳
- 设置页支持主题、托盘、开机自启和数据目录管理`,
  },
];
