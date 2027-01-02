import { defineStore } from "pinia";
import { open } from "@tauri-apps/plugin-dialog";
import {
  printEngineStatus,
  printFiles,
  printGetHistory,
  printClearHistory,
  printListPrinters,
  printListQueue,
  printClearQueue,
  printScanPdfs,
  printScanDetails,
  type FileStatusInfo,
  type PdfItem,
  type ScanDetail,
  type PrintEngineStatus,
  type PrintFailure,
  type PrintHistoryEntry,
  type PrintProgress,
  type PrintReport,
  type PrinterInfo,
  type QueueJob,
} from "../modules/print/api";
import { clampCopies, type DuplexMode } from "../lib/config";
import { basename } from "../lib/format";
import { useAppStore } from "./app";

let detailSeq = 0;

interface PrintState {
  dir: string;
  files: PdfItem[];
  selected: string[];
  printers: PrinterInfo[];
  printer: string;
  copies: number;
  duplex: DuplexMode;
  amountOverrides: Record<string, number>;
  loadingFiles: boolean;
  scanningAmounts: boolean;
  loadingPrinters: boolean;
  printing: boolean;
  progress: PrintProgress;
  failures: PrintFailure[];
  lastReport: PrintReport | null;
  engine: PrintEngineStatus | null;
  history: PrintHistoryEntry[];
  historyLoading: boolean;
  queueJobs: QueueJob[];
  queueLoading: boolean;
  runResults: Record<string, { ok: boolean; reason?: string | null }>;
  initialized: boolean;
}

export const usePrintStore = defineStore("print", {
  state: (): PrintState => ({
    dir: "",
    files: [],
    selected: [],
    printers: [],
    printer: "",
    copies: 1,
    duplex: "simplex",
    amountOverrides: {},
    loadingFiles: false,
    scanningAmounts: false,
    loadingPrinters: false,
    printing: false,
    progress: { index: 0, total: 0, name: "", ok: null },
    failures: [],
    lastReport: null,
    engine: null,
    history: [],
    historyLoading: false,
    queueJobs: [],
    queueLoading: false,
    runResults: {},
    initialized: false,
  }),
  getters: {
    selectedCount: (state) => state.selected.length,
    printableSelectedCount: (state) =>
      state.files.filter((f) => f.printable && state.selected.includes(f.path)).length,
    totalCount: (state) => state.files.length,
    selectedItems: (state) => state.files.filter((f) => state.selected.includes(f.path)),
    selectedPages: (state) =>
      state.files
        .filter((f) => f.printable && state.selected.includes(f.path))
        .reduce((sum, f) => sum + (f.pages ?? 0), 0),
    currentPrinter(state): PrinterInfo | undefined {
      return state.printers.find((p) => p.name === state.printer);
    },
    supportsDuplex(): boolean {
      return this.currentPrinter?.supportsDuplex ?? false;
    },
    progressPercent(state): number {
      if (!state.progress.total) return 0;
      return Math.round((state.progress.index / state.progress.total) * 100);
    },
    fileStatuses(state): Record<string, FileStatusInfo> {
      const result: Record<string, FileStatusInfo> = {};
      const latest = new Map<string, { ok: boolean; finishedAtMs: number }>();
      for (const entry of state.history) {
        const finishedAtMs = entry.finishedAtMs ?? (entry.time ? Date.parse(entry.time) : 0);
        for (const file of entry.files ?? []) {
          if (!latest.has(file.path)) {
            latest.set(file.path, { ok: file.ok, finishedAtMs: finishedAtMs || 0 });
          }
        }
      }
      for (const file of state.files) {
        if (!file.printable) {
          result[file.path] = { key: "preview", text: "仅预览", type: "info" };
          continue;
        }
        if (
          state.printing &&
          state.progress.ok === null &&
          state.progress.name === file.name
        ) {
          result[file.path] = { key: "printing", text: "打印中", type: "primary" };
          continue;
        }
        const queueJob = state.queueJobs.find(
          (job) => basename(job.document).toLowerCase() === file.name.toLowerCase(),
        );
        if (queueJob) {
          if (queueJob.status === "错误") {
            result[file.path] = { key: "failed", text: "失败", type: "danger" };
          } else if (queueJob.status === "打印中") {
            result[file.path] = { key: "printing", text: "打印中", type: "primary" };
          } else {
            result[file.path] = { key: "queued", text: "队列中", type: "warning" };
          }
          continue;
        }
        const run = state.runResults[file.path];
        if (run) {
          result[file.path] = run.ok
            ? { key: "submitted", text: "已提交", type: "info" }
            : { key: "failed", text: "失败", type: "danger" };
          continue;
        }
        const last = latest.get(file.path);
        if (last) {
          if (!last.ok) {
            result[file.path] = { key: "failed", text: "失败", type: "danger" };
          } else if (last.finishedAtMs > 0 && file.mtime > last.finishedAtMs) {
            result[file.path] = { key: "updated", text: "已更新", type: "warning" };
          } else {
            result[file.path] = { key: "submitted", text: "已提交", type: "info" };
          }
          continue;
        }
        result[file.path] = { key: "none", text: "未打印", type: "info" };
      }
      return result;
    },
  },
  actions: {
    async init() {
      if (this.initialized) return;
      const app = useAppStore();
      await app.init();
      const cfg = app.config.modules.print;
      this.dir = cfg.lastDir;
      this.copies = clampCopies(cfg.copies);
      this.duplex = cfg.duplex;
      this.amountOverrides = { ...(cfg.amountOverrides ?? {}) };
      this.printer = cfg.printer;
      await Promise.all([
        this.refreshPrinters(),
        this.refreshEngine(),
        this.refreshHistory(),
      ]);
      await this.refreshQueue();
      if (this.dir) await this.scan();
      this.initialized = true;
    },
    persist() {
      const app = useAppStore();
      app.config.modules.print = {
        lastDir: this.dir,
        printer: this.printer,
        copies: this.copies,
        duplex: this.duplex,
        amountOverrides: { ...this.amountOverrides },
      };
      app.persist();
    },
    async refreshPrinters() {
      this.loadingPrinters = true;
      try {
        this.printers = await printListPrinters();
        const exists = this.printers.some((p) => p.name === this.printer);
        if (!exists) {
          this.printer = this.printers.find((p) => p.isDefault)?.name ?? this.printers[0]?.name ?? "";
          this.persist();
        }
      } finally {
        this.loadingPrinters = false;
      }
    },
    async refreshEngine() {
      try {
        this.engine = await printEngineStatus();
      } catch {
        this.engine = { available: false, path: null };
      }
    },
    async refreshHistory() {
      this.historyLoading = true;
      try {
        this.history = await printGetHistory(100);
      } catch (error) {
        console.error("读取打印历史失败", error);
        this.history = [];
      } finally {
        this.historyLoading = false;
      }
    },
    async refreshQueue() {
      if (!this.printer) {
        this.queueJobs = [];
        return;
      }
      this.queueLoading = true;
      try {
        this.queueJobs = await printListQueue(this.printer);
      } catch (error) {
        console.error("读取打印队列失败", error);
        this.queueJobs = [];
      } finally {
        this.queueLoading = false;
      }
    },
    async clearQueue() {
      if (!this.printer) throw new Error("没有选择打印机");
      const count = await printClearQueue(this.printer);
      await Promise.all([this.refreshQueue(), this.refreshHistory()]);
      return count;
    },
    async clearHistory() {
      const count = await printClearHistory();
      this.history = [];
      this.runResults = {};
      return count;
    },
    async chooseDirectory() {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "选择发票所在文件夹",
        defaultPath: this.dir || undefined,
      });
      if (typeof picked === "string" && picked) {
        await this.setDirectory(picked);
      }
    },
    async setDirectory(dir: string) {
      if (!dir) return;
      this.dir = dir;
      this.persist();
      await this.scan();
    },
    async scan() {
      if (!this.dir) return;
      const dir = this.dir;
      this.loadingFiles = true;
      try {
        const files = await printScanPdfs(dir);
        if (this.dir !== dir) return;
        this.files = files;
        this.selected = this.files.map((f) => f.path);
        this.failures = [];
      } finally {
        if (this.dir === dir) this.loadingFiles = false;
      }
      if (this.dir === dir) void this.scanDetails();
    },
    async scanDetails() {
      const dir = this.dir;
      if (!dir) return;
      const seq = ++detailSeq;
      this.scanningAmounts = true;
      try {
        // 列表已经展示；金额/页数在后台逐项识别并通过 print-scan-detail 事件回填。
        await printScanDetails(dir);
      } catch (error) {
        console.error("识别金额失败", error);
      } finally {
        if (seq === detailSeq) this.scanningAmounts = false;
      }
    },
    applyScanDetail(detail: ScanDetail) {
      if (detail.dir !== this.dir) return;
      const file = this.files.find((item) => item.path === detail.path);
      if (!file) return;
      file.amount = detail.amount;
      if (detail.pages !== null) file.pages = detail.pages;
    },
    finishScanDetails(dir: string) {
      if (dir === this.dir) this.scanningAmounts = false;
    },
    toggle(path: string) {
      const index = this.selected.indexOf(path);
      if (index >= 0) this.selected.splice(index, 1);
      else this.selected.push(path);
    },
    setSelected(path: string, value: boolean) {
      const index = this.selected.indexOf(path);
      if (value && index < 0) this.selected.push(path);
      if (!value && index >= 0) this.selected.splice(index, 1);
    },
    setAll(value: boolean) {
      this.selected = value ? this.files.map((f) => f.path) : [];
    },
    invert() {
      const selected = new Set(this.selected);
      this.selected = this.files.filter((f) => !selected.has(f.path)).map((f) => f.path);
    },
    clearSelection() {
      this.selected = [];
    },
    setPrinter(name: string) {
      this.printer = name;
      if (!this.supportsDuplex && this.duplex !== "simplex") this.duplex = "simplex";
      this.persist();
      void this.refreshQueue();
    },
    setCopies(value: number) {
      this.copies = clampCopies(value);
      this.persist();
    },
    setDuplex(value: DuplexMode) {
      this.duplex = value;
      this.persist();
    },
    setAmount(path: string, value: number | null) {
      const next = { ...this.amountOverrides };
      if (value === null || !Number.isFinite(value) || value < 0) {
        delete next[path];
      } else {
        next[path] = Math.round(value * 100) / 100;
      }
      this.amountOverrides = next;
      this.persist();
    },
    onProgress(progress: PrintProgress) {
      this.progress = progress;
      if (progress.name && progress.ok !== null) {
        const file = this.files.find((item) => item.name === progress.name);
        if (file) {
          this.runResults[file.path] = { ok: progress.ok, reason: null };
        }
      }
    },
    async print(paths?: string[]) {
      const requested = paths ?? this.selected;
      const targets = requested.filter((path) =>
        this.files.some((file) => file.path === path && file.printable),
      );
      if (!targets.length || this.printing) return null;
      if (!this.printer) {
        throw new Error("没有可用的打印机");
      }
      this.printing = true;
      this.failures = [];
      this.lastReport = null;
      this.runResults = {};
      this.progress = { index: 0, total: targets.length, name: "", ok: null };
      try {
        const report = await printFiles(targets, this.printer, this.copies, this.duplex);
        this.lastReport = report;
        this.failures = report.failed;
        return report;
      } finally {
        this.printing = false;
        this.runResults = {};
        await Promise.all([this.refreshHistory(), this.refreshQueue()]);
      }
    },
    async retryFailed() {
      const paths = this.failures.map((f) => f.path);
      if (paths.length) return this.print(paths);
      return null;
    },
  },
});
