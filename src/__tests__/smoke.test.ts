import { describe, expect, it } from "vitest";
import pkg from "../../package.json";
import appVueRaw from "../App.vue?raw";
import appTileRaw from "../components/AppTile.vue?raw";
import folderOverlayRaw from "../components/FolderOverlay.vue?raw";
import folderTileRaw from "../components/FolderTile.vue?raw";
import settingsOverlayRaw from "../components/SettingsOverlay.vue?raw";
import ipcTsRaw from "../ipc.ts?raw";

describe("前端基线与安全守门测试", () => {
  it("package.json 依赖中不包含被禁止的高危 Tauri 插件", () => {
    const deps = Object.keys(pkg.dependencies ?? {});
    const forbidden = [
      "@tauri-apps/plugin-shell",
      "@tauri-apps/plugin-opener",
      "@tauri-apps/plugin-fs",
      "@tauri-apps/plugin-http",
    ];
    for (const name of forbidden) {
      expect(deps).not.toContain(name);
    }
  });

  it("所有 Vue 组件均不允许使用 v-html 渲染应用或文件夹名称", () => {
    const sources = [
      appVueRaw,
      appTileRaw,
      folderTileRaw,
      folderOverlayRaw,
      settingsOverlayRaw,
    ];
    for (const raw of sources) {
      expect(raw).not.toMatch(/\bv-html\b/);
    }
  });

  it("已清理阶段 0 遗留的 ping 命令及阶段 2a 的 save_layout_order 命令调用", () => {
    expect(ipcTsRaw).not.toMatch(/["']ping["']/);
    expect(ipcTsRaw).not.toMatch(/["']save_layout_order["']/);
  });
});
