import { describe, expect, it, vi } from "vitest";
import {
  buildLayoutSearchIndex,
  buildSearchIndex,
  createLaunchErrorToast,
  createLaunchSuccessToast,
  filterAppsByName,
  filterIndexedApps,
  filterLayoutSearchEntries,
  launchAppWithFeedback,
  resolveEscapeAction,
  toggleAutostartWithRollback,
} from "../apps";
import type { AppItem, LayoutItem } from "../ipc";

const sampleApps: AppItem[] = [
  { id: "0000000000000001", name: "企业微信", icon: "data:image/png;base64,AA==" },
  { id: "0000000000000002", name: "Visual Studio Code", icon: "data:image/png;base64,BB==" },
  { id: "0000000000000003", name: "微信", icon: "data:image/png;base64,CC==" },
  { id: "0000000000000004", name: "网易云音乐", icon: "data:image/png;base64,DD==" },
  { id: "0000000000000005", name: "记事本", icon: "data:image/png;base64,EE==" },
  { id: "0000000000000006", name: "Antigravity Tools", icon: "data:image/png;base64,FF==" },
];

describe("应用名称与拼音搜索过滤逻辑", () => {
  it("空字符串或纯空白返回全部应用并保持原布局顺序", () => {
    const empty = filterAppsByName(sampleApps, "");
    expect(empty.map((a) => a.id)).toEqual(sampleApps.map((a) => a.id));
    expect(filterAppsByName(sampleApps, "   ")).toHaveLength(sampleApps.length);
  });

  it("中文应用支持全拼连写（weixin）与首字母（wx）命中", () => {
    const byFull = filterAppsByName(sampleApps, "weixin");
    expect(byFull.map((a) => a.name)).toEqual(["微信", "企业微信"]);

    const byInitials = filterAppsByName(sampleApps, "wx");
    expect(byInitials.map((a) => a.name)).toEqual(["微信", "企业微信"]);

    const byNetease = filterAppsByName(sampleApps, "wyyyl");
    expect(byNetease.map((a) => a.name)).toEqual(["网易云音乐"]);

    // 兼容 Windows 中文输入法组合态中的撇号分隔符（如 w'x、w'y'y'y'l）
    expect(filterAppsByName(sampleApps, "w'x").map((a) => a.name)).toEqual([
      "微信",
      "企业微信",
    ]);
    expect(filterAppsByName(sampleApps, "w'y'y'y'l").map((a) => a.name)).toEqual(
      ["网易云音乐"],
    );
  });

  it("英文多词应用支持首字母与词首缩写命中（Visual Studio Code -> vscode / vsc）", () => {
    const byVscode = filterAppsByName(sampleApps, "vscode");
    expect(byVscode.map((a) => a.name)).toEqual(["Visual Studio Code"]);

    const byVsc = filterAppsByName(sampleApps, "vsc");
    expect(byVsc.map((a) => a.name)).toEqual(["Visual Studio Code"]);

    const byStudio = filterAppsByName(sampleApps, "  studio  ");
    expect(byStudio.map((a) => a.name)).toEqual(["Visual Studio Code"]);
  });

  it("中文查询走原名匹配且不误匹配其他应用", () => {
    const matched = filterAppsByName(sampleApps, "音乐");
    expect(matched.map((a) => a.name)).toEqual(["网易云音乐"]);

    const wechat = filterAppsByName(sampleApps, "微信");
    expect(wechat.map((a) => a.name)).toEqual(["微信", "企业微信"]);
  });

  it("开头命中优先，其余严格保持拖拽后的布局顺序", () => {
    const customOrder: AppItem[] = [
      { id: "a", name: "超级工具箱", icon: "data:image/png;base64,AA==" },
      { id: "b", name: "企业微信", icon: "data:image/png;base64,AA==" },
      { id: "c", name: "小微信助手", icon: "data:image/png;base64,AA==" },
      { id: "d", name: "微信", icon: "data:image/png;base64,AA==" },
      { id: "e", name: "微信开发者工具", icon: "data:image/png;base64,AA==" },
    ];
    const indexed = buildSearchIndex(customOrder);
    // "微信" 与 "微信开发者工具" 开头命中且相互保持原序；"企业微信" 与 "小微信助手" 非开头命中且相互保持原序
    const res = filterIndexedApps(indexed, "weixin");
    expect(res.map((a) => a.name)).toEqual([
      "微信",
      "微信开发者工具",
      "企业微信",
      "小微信助手",
    ]);
  });

  it("无匹配项时返回空数组", () => {
    expect(filterAppsByName(sampleApps, "不存在的应用")).toEqual([]);
    expect(filterAppsByName(sampleApps, "zzzzz")).toEqual([]);
  });

  it("搜索覆盖文件夹内应用，平铺返回并携带所属文件夹标签", () => {
    const appMap = new Map(sampleApps.map((app) => [app.id, app]));
    const layout: LayoutItem[] = [
      {
        type: "folder",
        id: "folder-0123456789abcdef",
        name: "社交通讯",
        children: ["0000000000000001", "0000000000000003"],
      },
      { type: "app", id: "0000000000000002" },
      {
        type: "folder",
        id: "folder-fedcba9876543210",
        name: "影音娱乐",
        children: ["0000000000000004", "0000000000000005"],
      },
      { type: "app", id: "0000000000000006" },
    ];

    const indexed = buildLayoutSearchIndex(layout, appMap);
    const wxHits = filterLayoutSearchEntries(indexed, "wx");
    expect(wxHits).toEqual([
      {
        app: sampleApps[2],
        folderId: "folder-0123456789abcdef",
        folderName: "社交通讯",
      },
      {
        app: sampleApps[0],
        folderId: "folder-0123456789abcdef",
        folderName: "社交通讯",
      },
    ]);

    const vscodeHits = filterLayoutSearchEntries(indexed, "vscode");
    expect(vscodeHits).toEqual([
      {
        app: sampleApps[1],
        folderId: null,
        folderName: null,
      },
    ]);

    const musicHits = filterLayoutSearchEntries(indexed, "wyyyl");
    expect(musicHits).toEqual([
      {
        app: sampleApps[3],
        folderId: "folder-fedcba9876543210",
        folderName: "影音娱乐",
      },
    ]);
  });
});

describe("启动成功与失败提示逻辑", () => {
  it("正确生成成功与失败提示对象", () => {
    expect(createLaunchSuccessToast("记事本")).toEqual({
      kind: "success",
      message: "已启动：记事本",
    });
    expect(createLaunchErrorToast("安全校验失败：未找到应用")).toEqual({
      kind: "error",
      message: "启动失败：安全校验失败：未找到应用",
    });
    expect(createLaunchErrorToast(new Error("权限不足"))).toEqual({
      kind: "error",
      message: "启动失败：权限不足",
    });
  });

  it("启动成功时仅传递编号 id 并返回「已启动：名称」提示", async () => {
    const mockLauncher = vi.fn(async (_id: string) => {});
    const toast = await launchAppWithFeedback(sampleApps[4], mockLauncher);

    expect(mockLauncher).toHaveBeenCalledTimes(1);
    expect(mockLauncher).toHaveBeenCalledWith("0000000000000005");
    expect(toast).toEqual({
      kind: "success",
      message: "已启动：记事本",
    });
  });

  it("启动失败时展示后端返回的错误信息", async () => {
    const mockLauncher = vi.fn(async (_id: string) => {
      throw "安全校验失败：快捷方式路径不在允许的白名单根目录内";
    });
    const toast = await launchAppWithFeedback(sampleApps[1], mockLauncher);

    expect(mockLauncher).toHaveBeenCalledWith("0000000000000002");
    expect(toast).toEqual({
      kind: "error",
      message: "启动失败：安全校验失败：快捷方式路径不在允许的白名单根目录内",
    });
  });
});

describe("Esc 行为与开机自启切换回滚逻辑", () => {
  it("按 Esc 时搜索框有内容先清空，为空则隐藏窗口", () => {
    expect(resolveEscapeAction("code")).toBe("clear");
    expect(resolveEscapeAction(" ")).toBe("clear");
    expect(resolveEscapeAction("")).toBe("hide");
  });

  it("开机自启切换成功时更新为后端返回的实际状态", async () => {
    const setter = vi.fn(async (enabled: boolean) => enabled);
    const res = await toggleAutostartWithRollback(false, true, setter);

    expect(setter).toHaveBeenCalledWith(true);
    expect(res).toEqual({
      enabled: true,
      toast: { kind: "success", message: "已开启开机自启" },
    });
  });

  it("开机自启切换失败时回滚到原状态并提示后端错误", async () => {
    const setter = vi.fn(async (_enabled: boolean) => {
      throw "拒绝写入注册表";
    });
    const res = await toggleAutostartWithRollback(false, true, setter);

    expect(setter).toHaveBeenCalledWith(true);
    expect(res).toEqual({
      enabled: false,
      toast: { kind: "error", message: "设置开机自启失败：拒绝写入注册表" },
    });
  });
});
