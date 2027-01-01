import { describe, expect, it } from "vitest";
import type { AppItem, LayoutItem } from "../ipc";
import {
  DEFAULT_FOLDER_NAME,
  addAppToFolder,
  buildAppFolderMap,
  createFolderFromApps,
  flattenAppsInLayoutOrder,
  generateFolderId,
  isValidFolderId,
  removeAppFromFolder,
  renameFolder,
  reorderFolderChildren,
  reorderTopLevelItems,
  validateFolderName,
} from "../layout";

const F1 = "folder-0123456789abcdef";
const F2 = "folder-fedcba9876543210";

describe("布局与文件夹纯逻辑（layout.ts）", () => {
  it("生成的文件夹编号满足 folder- + 16 位小写十六进制且避开已有冲突", () => {
    const existing = new Set<string>([F1, F2]);
    const id = generateFolderId(existing);
    expect(isValidFolderId(id)).toBe(true);
    expect(existing.has(id)).toBe(false);

    expect(isValidFolderId("folder-0123456789ABCDEF")).toBe(false);
    expect(isValidFolderId("folder-short")).toBe(false);
    expect(isValidFolderId("0123456789abcdef")).toBe(false);
  });

  it("文件夹名称校验去空白且限制 1-30 字符并拒绝控制字符", () => {
    expect(validateFolderName("  常用工具  ")).toEqual({
      ok: true,
      value: "常用工具",
    });
    expect(validateFolderName("   ").ok).toBe(false);
    expect(validateFolderName("名".repeat(31)).ok).toBe(false);
    expect(validateFolderName("非法\n名称").ok).toBe(false);
    expect(validateFolderName("名".repeat(30))).toEqual({
      ok: true,
      value: "名".repeat(30),
    });
  });

  it("创建文件夹：将拖动的顶层应用合并到目标应用位置，默认名为「文件夹」", () => {
    const items: LayoutItem[] = [
      { type: "app", id: "a" },
      { type: "app", id: "b" },
      { type: "app", id: "c" },
    ];
    const created = createFolderFromApps(items, "a", "b", { folderId: F1 });
    expect(created).not.toBeNull();
    expect(created?.folderId).toBe(F1);
    expect(created?.items).toEqual([
      {
        type: "folder",
        id: F1,
        name: DEFAULT_FOLDER_NAME,
        children: ["b", "a"],
      },
      { type: "app", id: "c" },
    ]);

    // 不能与自己合并，也不能与文件夹合并
    expect(createFolderFromApps(items, "a", "a")).toBeNull();
    expect(createFolderFromApps(created!.items, "c", F1)).toBeNull();
  });

  it("加入文件夹：顶层应用移入已有文件夹末尾，不允许把文件夹拖进另一个文件夹", () => {
    const items: LayoutItem[] = [
      { type: "folder", id: F1, name: "办公", children: ["a", "b"] },
      { type: "app", id: "c" },
      { type: "folder", id: F2, name: "开发", children: ["d", "e"] },
    ];

    const updated = addAppToFolder(items, "c", F1);
    expect(updated).toEqual([
      { type: "folder", id: F1, name: "办公", children: ["a", "b", "c"] },
      { type: "folder", id: F2, name: "开发", children: ["d", "e"] },
    ]);

    // 不允许将文件夹加入另一个文件夹
    expect(addAppToFolder(items, F2, F1)).toBeNull();
  });

  it("移出文件夹：剩余 >= 2 个时保留文件夹，应用插入指定顶层位置", () => {
    const items: LayoutItem[] = [
      { type: "app", id: "x" },
      { type: "folder", id: F1, name: "办公", children: ["a", "b", "c"] },
      { type: "app", id: "y" },
    ];

    const res = removeAppFromFolder(items, F1, "b", 0);
    expect(res).toEqual({
      items: [
        { type: "app", id: "b" },
        { type: "app", id: "x" },
        { type: "folder", id: F1, name: "办公", children: ["a", "c"] },
        { type: "app", id: "y" },
      ],
      dissolved: false,
      remainingFolderId: F1,
    });
  });

  it("移出后文件夹只剩 1 个应用时自动解散回顶层，剩余应用占据文件夹原位置", () => {
    const items: LayoutItem[] = [
      { type: "app", id: "x" },
      { type: "folder", id: F1, name: "临时", children: ["a", "b"] },
      { type: "app", id: "y" },
    ];

    const res = removeAppFromFolder(items, F1, "b");
    expect(res).toEqual({
      items: [
        { type: "app", id: "x" },
        { type: "app", id: "a" },
        { type: "app", id: "b" },
        { type: "app", id: "y" },
      ],
      dissolved: true,
      remainingFolderId: null,
    });
  });

  it("移出文件夹中最后一个可见应用时不产生空文件夹，文件夹直接消失且应用回顶层", () => {
    const items: LayoutItem[] = [
      { type: "app", id: "x" },
      { type: "folder", id: F1, name: "单应用离线残留", children: ["a"] },
      { type: "app", id: "y" },
    ];

    const res = removeAppFromFolder(items, F1, "a", 2);
    expect(res).toEqual({
      items: [
        { type: "app", id: "x" },
        { type: "app", id: "y" },
        { type: "app", id: "a" },
      ],
      dissolved: true,
      remainingFolderId: null,
    });
  });

  it("文件夹内重排与顶层重排互不干扰", () => {
    const items: LayoutItem[] = [
      { type: "app", id: "x" },
      { type: "folder", id: F1, name: "工具", children: ["a", "b", "c"] },
      { type: "app", id: "y" },
    ];

    const reorderedChildren = reorderFolderChildren(items, F1, 0, 2);
    expect(reorderedChildren).toEqual([
      { type: "app", id: "x" },
      { type: "folder", id: F1, name: "工具", children: ["b", "c", "a"] },
      { type: "app", id: "y" },
    ]);

    const reorderedTop = reorderTopLevelItems(reorderedChildren!, 1, 0);
    expect(reorderedTop).toEqual([
      { type: "folder", id: F1, name: "工具", children: ["b", "c", "a"] },
      { type: "app", id: "x" },
      { type: "app", id: "y" },
    ]);
  });

  it("重命名文件夹并映射所属文件夹与展开布局顺序", () => {
    const items: LayoutItem[] = [
      { type: "folder", id: F1, name: "文件夹", children: ["a", "b"] },
      { type: "app", id: "c" },
    ];

    const bad = renameFolder(items, F1, "   ");
    expect(bad.ok).toBe(false);

    const renamed = renameFolder(items, F1, "  开发套件  ");
    expect(renamed.ok).toBe(true);
    if (!renamed.ok) {
      return;
    }
    expect(renamed.name).toBe("开发套件");

    const folderMap = buildAppFolderMap(renamed.items);
    expect(folderMap.get("a")).toEqual({ folderId: F1, folderName: "开发套件" });
    expect(folderMap.get("b")).toEqual({ folderId: F1, folderName: "开发套件" });
    expect(folderMap.has("c")).toBe(false);

    const appMap = new Map<string, AppItem>([
      ["a", { id: "a", name: "App A", icon: "" }],
      ["b", { id: "b", name: "App B", icon: "" }],
      ["c", { id: "c", name: "App C", icon: "" }],
    ]);
    expect(
      flattenAppsInLayoutOrder(renamed.items, appMap).map((a) => a.id),
    ).toEqual(["a", "b", "c"]);
  });
});
