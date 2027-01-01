import { reorderList } from "./drag";
import type { AppItem, LayoutFolderItem, LayoutItem } from "./ipc";

export const DEFAULT_FOLDER_NAME = "文件夹";
export const FOLDER_ID_PREFIX = "folder-";
export const MAX_FOLDER_NAME_CHARS = 30;

const FOLDER_ID_REGEX = /^folder-[0-9a-f]{16}$/;
// eslint-disable-next-line no-control-regex
const CONTROL_CHAR_REGEX = /[\u0000-\u001f\u007f-\u009f]/;

export interface FolderCreateResult {
  items: LayoutItem[];
  folderId: string;
}

export interface FolderRemoveResult {
  items: LayoutItem[];
  dissolved: boolean;
  remainingFolderId: string | null;
}

export type FolderNameValidation =
  | { ok: true; value: string }
  | { ok: false; error: string };

export type FolderRenameResult =
  | { ok: true; items: LayoutItem[]; name: string }
  | { ok: false; error: string };

export interface AppFolderMeta {
  folderId: string;
  folderName: string;
}

export function isValidFolderId(id: string): boolean {
  return FOLDER_ID_REGEX.test(id);
}

/** 校验文件夹名称：禁止控制字符，去首尾空白后须为 1..=30 字符。 */
export function validateFolderName(raw: string): FolderNameValidation {
  if (CONTROL_CHAR_REGEX.test(raw)) {
    return { ok: false, error: "文件夹名称不能包含控制字符" };
  }
  const trimmed = raw.trim();
  const charCount = [...trimmed].length;
  if (charCount === 0 || charCount > MAX_FOLDER_NAME_CHARS) {
    return {
      ok: false,
      error: `文件夹名称长度必须在 1 到 ${MAX_FOLDER_NAME_CHARS} 个字符之间`,
    };
  }
  return { ok: true, value: trimmed };
}

/** 生成符合后端约束（`folder-` + 16 位小写十六进制）且不与已有编号冲突的文件夹编号。 */
export function generateFolderId(existingIds?: ReadonlySet<string>): string {
  const bytes = new Uint8Array(8);
  for (let attempt = 0; attempt < 32; attempt += 1) {
    globalThis.crypto.getRandomValues(bytes);
    let hex = "";
    for (const byte of bytes) {
      hex += byte.toString(16).padStart(2, "0");
    }
    const candidate = `${FOLDER_ID_PREFIX}${hex}`;
    if (!existingIds || !existingIds.has(candidate)) {
      return candidate;
    }
  }
  throw new Error("生成唯一文件夹编号失败");
}

function collectFolderIds(items: readonly LayoutItem[]): Set<string> {
  const ids = new Set<string>();
  for (const item of items) {
    if (item.type === "folder") {
      ids.add(item.id);
    }
  }
  return ids;
}

export function findFolderById(
  items: readonly LayoutItem[],
  folderId: string,
): LayoutFolderItem | null {
  for (const item of items) {
    if (item.type === "folder" && item.id === folderId) {
      return item;
    }
  }
  return null;
}

/** 顶层重排（支持应用与文件夹）。 */
export function reorderTopLevelItems(
  items: readonly LayoutItem[],
  fromIndex: number,
  toIndex: number,
): LayoutItem[] {
  return reorderList(items, fromIndex, toIndex);
}

/**
 * 将顶层拖拽的应用与另一个顶层目标应用合并为新文件夹：
 * - 新文件夹落在目标应用所在位置；
 * - 子应用顺序为 `[targetAppId, draggedAppId]`；
 * - 不允许文件夹与任何条目合并。
 */
export function createFolderFromApps(
  items: readonly LayoutItem[],
  draggedAppId: string,
  targetAppId: string,
  options?: { folderId?: string; name?: string },
): FolderCreateResult | null {
  if (draggedAppId === targetAppId) {
    return null;
  }

  const draggedIdx = items.findIndex(
    (item) => item.type === "app" && item.id === draggedAppId,
  );
  const targetIdx = items.findIndex(
    (item) => item.type === "app" && item.id === targetAppId,
  );
  if (draggedIdx < 0 || targetIdx < 0) {
    return null;
  }

  const existingIds = collectFolderIds(items);
  const folderId = options?.folderId ?? generateFolderId(existingIds);
  if (!isValidFolderId(folderId) || existingIds.has(folderId)) {
    return null;
  }

  const checkedName = validateFolderName(options?.name ?? DEFAULT_FOLDER_NAME);
  if (!checkedName.ok) {
    return null;
  }

  const folder: LayoutFolderItem = {
    type: "folder",
    id: folderId,
    name: checkedName.value,
    children: [targetAppId, draggedAppId],
  };

  const next: LayoutItem[] = [];
  for (const item of items) {
    if (item.type === "app" && item.id === draggedAppId) {
      continue;
    }
    if (item.type === "app" && item.id === targetAppId) {
      next.push(folder);
    } else {
      next.push(item);
    }
  }

  return { items: next, folderId };
}

/** 将顶层应用加入指定文件夹末尾；不允许拖入文件夹或其他非顶层条目。 */
export function addAppToFolder(
  items: readonly LayoutItem[],
  appId: string,
  folderId: string,
): LayoutItem[] | null {
  const appIdx = items.findIndex(
    (item) => item.type === "app" && item.id === appId,
  );
  const folderIdx = items.findIndex(
    (item) => item.type === "folder" && item.id === folderId,
  );
  if (appIdx < 0 || folderIdx < 0) {
    return null;
  }

  const targetFolder = items[folderIdx];
  if (
    targetFolder.type !== "folder" ||
    targetFolder.children.includes(appId)
  ) {
    return null;
  }

  const next: LayoutItem[] = [];
  for (const item of items) {
    if (item.type === "app" && item.id === appId) {
      continue;
    }
    if (item.type === "folder" && item.id === folderId) {
      next.push({
        ...item,
        children: [...item.children, appId],
      });
    } else {
      next.push(item);
    }
  }

  return next;
}

/**
 * 将子应用移出文件夹并放回顶层：
 * - 若移出后文件夹只剩 1 个应用：自动解散文件夹，剩余应用占据文件夹原位置，移出的应用插在指定顶层索引（默认紧跟其后）；
 * - 若移出后文件夹为空（如离线应用导致原本仅 1 个可见项）：文件夹直接消失，移出应用放回顶层；
 * - 若移出后仍剩 >= 2 个应用：保留文件夹，移出应用插入指定顶层索引（默认紧跟文件夹之后）。
 */
export function removeAppFromFolder(
  items: readonly LayoutItem[],
  folderId: string,
  appId: string,
  insertAtTopLevelIndex?: number,
): FolderRemoveResult | null {
  const folderIdx = items.findIndex(
    (item) => item.type === "folder" && item.id === folderId,
  );
  if (folderIdx < 0) {
    return null;
  }

  const folder = items[folderIdx];
  if (folder.type !== "folder" || !folder.children.includes(appId)) {
    return null;
  }

  const remaining = folder.children.filter((id) => id !== appId);
  const next = [...items];

  if (remaining.length === 0) {
    next.splice(folderIdx, 1);
    const rawIdx = insertAtTopLevelIndex ?? folderIdx;
    const clampedIdx = Math.max(0, Math.min(rawIdx, next.length));
    next.splice(clampedIdx, 0, { type: "app", id: appId });
    return { items: next, dissolved: true, remainingFolderId: null };
  }

  if (remaining.length === 1) {
    // 只剩 1 个应用时自动解散回顶层，占据原文件夹位置
    next[folderIdx] = { type: "app", id: remaining[0] };
    const rawIdx = insertAtTopLevelIndex ?? folderIdx + 1;
    const clampedIdx = Math.max(0, Math.min(rawIdx, next.length));
    next.splice(clampedIdx, 0, { type: "app", id: appId });
    return { items: next, dissolved: true, remainingFolderId: null };
  }

  next[folderIdx] = {
    ...folder,
    children: remaining,
  };
  const rawIdx = insertAtTopLevelIndex ?? folderIdx + 1;
  const clampedIdx = Math.max(0, Math.min(rawIdx, next.length));
  next.splice(clampedIdx, 0, { type: "app", id: appId });
  return { items: next, dissolved: false, remainingFolderId: folderId };
}

/** 文件夹内子应用拖拽重排。 */
export function reorderFolderChildren(
  items: readonly LayoutItem[],
  folderId: string,
  fromIndex: number,
  toIndex: number,
): LayoutItem[] | null {
  const folderIdx = items.findIndex(
    (item) => item.type === "folder" && item.id === folderId,
  );
  if (folderIdx < 0) {
    return null;
  }
  const folder = items[folderIdx];
  if (
    folder.type !== "folder" ||
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= folder.children.length ||
    toIndex >= folder.children.length
  ) {
    return null;
  }

  const nextChildren = reorderList(folder.children, fromIndex, toIndex);
  const next = [...items];
  next[folderIdx] = {
    ...folder,
    children: nextChildren,
  };
  return next;
}

/** 校验并重命名指定文件夹。 */
export function renameFolder(
  items: readonly LayoutItem[],
  folderId: string,
  rawName: string,
): FolderRenameResult {
  const checked = validateFolderName(rawName);
  if (!checked.ok) {
    return checked;
  }

  const folderIdx = items.findIndex(
    (item) => item.type === "folder" && item.id === folderId,
  );
  if (folderIdx < 0) {
    return { ok: false, error: "未找到目标文件夹" };
  }

  const folder = items[folderIdx];
  if (folder.type !== "folder") {
    return { ok: false, error: "目标条目不是文件夹" };
  }

  const next = [...items];
  next[folderIdx] = {
    ...folder,
    name: checked.value,
  };
  return { ok: true, items: next, name: checked.value };
}

/** 建立应用 id -> 所属文件夹元信息映射，用于搜索结果展示所属文件夹标签。 */
export function buildAppFolderMap(
  items: readonly LayoutItem[],
): Map<string, AppFolderMeta> {
  const map = new Map<string, AppFolderMeta>();
  for (const item of items) {
    if (item.type === "folder") {
      for (const childId of item.children) {
        map.set(childId, { folderId: item.id, folderName: item.name });
      }
    }
  }
  return map;
}

/** 按当前布局顺序展开全部在线应用（用于搜索索引保序）。 */
export function flattenAppsInLayoutOrder(
  items: readonly LayoutItem[],
  appMap: ReadonlyMap<string, AppItem>,
): AppItem[] {
  const result: AppItem[] = [];
  const seen = new Set<string>();

  for (const item of items) {
    if (item.type === "app") {
      const app = appMap.get(item.id);
      if (app && !seen.has(app.id)) {
        seen.add(app.id);
        result.push(app);
      }
    } else {
      for (const childId of item.children) {
        const app = appMap.get(childId);
        if (app && !seen.has(app.id)) {
          seen.add(app.id);
          result.push(app);
        }
      }
    }
  }

  return result;
}
