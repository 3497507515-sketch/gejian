import { pinyin } from "pinyin-pro";
import type { AppItem, LayoutItem } from "./ipc";
import { buildAppFolderMap, flattenAppsInLayoutOrder } from "./layout";

export interface LaunchToast {
  kind: "success" | "error";
  message: string;
}

export type EscapeAction = "clear" | "hide";

export interface IndexedApp {
  app: AppItem;
  lowerName: string;
  compactName: string;
  fullPinyin: string;
  initials: string;
  tokens: string[];
}

const CJK_REGEX = /[\u4e00-\u9fff]/;

function splitWordTokens(segment: string): string[] {
  return segment
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2")
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter((token) => token.length > 0);
}

/** 将应用名称切分为拼音音节与英文/数字词元，供全拼、首字母与混合词首前缀匹配使用。 */
export function buildAppTokens(name: string): string[] {
  const tokens: string[] = [];
  let asciiBuffer = "";

  const flushAscii = () => {
    if (asciiBuffer.length > 0) {
      tokens.push(...splitWordTokens(asciiBuffer));
      asciiBuffer = "";
    }
  };

  for (const ch of name) {
    if (CJK_REGEX.test(ch)) {
      flushAscii();
      const py = pinyin(ch, { toneType: "none", v: true })
        .replace(/\s+/g, "")
        .toLowerCase();
      if (py.length > 0) {
        tokens.push(py);
      }
    } else {
      asciiBuffer += ch;
    }
  }
  flushAscii();

  return tokens;
}

/** 为应用列表预计算搜索索引：原名小写、全拼连写、拼音/词首字母与词元序列。 */
export function buildSearchIndex(apps: readonly AppItem[]): IndexedApp[] {
  return apps.map((app) => {
    const lowerName = app.name.toLowerCase();
    const compactName = lowerName.replace(/\s+/g, "");
    const tokens = buildAppTokens(app.name);
    const fullPinyin = tokens.join("");
    const initials = tokens.map((t) => t[0] ?? "").join("");
    return {
      app,
      lowerName,
      compactName,
      fullPinyin,
      initials,
      tokens,
    };
  });
}

/**
 * 判断查询串是否可以从 `startIdx` 起按连续词元前缀匹配（如 `vscode` 匹配 `["visual","studio","code"]`，
 * `wx`/`weixin`/`weix` 匹配 `["wei","xin"]`）。
 */
function matchesTokensAt(
  tokens: readonly string[],
  startIdx: number,
  query: string,
): boolean {
  const qLen = query.length;
  if (qLen === 0) {
    return true;
  }

  const visited = new Set<number>();

  function dfs(ti: number, qi: number): boolean {
    if (qi === qLen) {
      return true;
    }
    if (ti >= tokens.length) {
      return false;
    }
    const key = (ti << 12) | qi;
    if (visited.has(key)) {
      return false;
    }
    visited.add(key);

    const tok = tokens[ti];
    const remaining = qLen - qi;

    // 剩余查询串作为当前词元的前缀完整命中
    if (remaining <= tok.length && tok.startsWith(query.slice(qi))) {
      return true;
    }
    // 消耗当前词元首字母后跳到下一词元（支持 wx、vsc、vscode）
    if (tok.length > 0 && tok[0] === query[qi]) {
      if (dfs(ti + 1, qi + 1)) {
        return true;
      }
    }
    // 消耗完整当前词元后跳到下一词元（支持 weixin、weix、studiocode）
    if (tok.length > 1 && remaining > tok.length && query.startsWith(tok, qi)) {
      if (dfs(ti + 1, qi + tok.length)) {
        return true;
      }
    }

    return false;
  }

  return dfs(startIdx, 0);
}

function matchesAnyTokenStart(tokens: readonly string[], query: string): boolean {
  for (let i = 0; i < tokens.length; i += 1) {
    if (matchesTokensAt(tokens, i, query)) {
      return true;
    }
  }
  return false;
}

/**
 * 使用预计算索引执行搜索过滤：
 * - 空查询返回全部应用并保持原布局顺序；
 * - 中文查询走原名匹配；
 * - 英文/拼音查询走原名、全拼、首字母及连续词首前缀匹配；
 * - 名称/拼音开头命中的排前面，其余保持原有布局顺序。
 */
export function filterIndexedApps(
  indexed: readonly IndexedApp[],
  rawQuery: string,
): AppItem[] {
  const trimmedLower = rawQuery.trim().toLowerCase();
  const compactQuery = trimmedLower.replace(/[\s']/g, "");
  if (!compactQuery) {
    return indexed.map((entry) => entry.app);
  }

  const isChineseQuery = CJK_REGEX.test(compactQuery);
  const prefixMatches: AppItem[] = [];
  const otherMatches: AppItem[] = [];

  for (const entry of indexed) {
    if (isChineseQuery) {
      const matched =
        entry.lowerName.includes(trimmedLower) ||
        entry.compactName.includes(compactQuery);
      if (!matched) {
        continue;
      }
      const isPrefix =
        entry.lowerName.startsWith(trimmedLower) ||
        entry.compactName.startsWith(compactQuery);
      if (isPrefix) {
        prefixMatches.push(entry.app);
      } else {
        otherMatches.push(entry.app);
      }
      continue;
    }

    const matched =
      entry.lowerName.includes(trimmedLower) ||
      entry.compactName.includes(compactQuery) ||
      entry.fullPinyin.includes(compactQuery) ||
      entry.initials.includes(compactQuery) ||
      matchesAnyTokenStart(entry.tokens, compactQuery);
    if (!matched) {
      continue;
    }

    const isPrefix =
      entry.lowerName.startsWith(trimmedLower) ||
      entry.compactName.startsWith(compactQuery) ||
      entry.fullPinyin.startsWith(compactQuery) ||
      entry.initials.startsWith(compactQuery) ||
      matchesTokensAt(entry.tokens, 0, compactQuery);
    if (isPrefix) {
      prefixMatches.push(entry.app);
    } else {
      otherMatches.push(entry.app);
    }
  }

  return [...prefixMatches, ...otherMatches];
}

export interface SearchResultItem {
  app: AppItem;
  folderId: string | null;
  folderName: string | null;
}

export interface IndexedSearchEntry extends IndexedApp {
  folderId: string | null;
  folderName: string | null;
}

/** 按布局顺序为顶层与文件夹内的全部应用构建搜索索引，并携带所属文件夹名。 */
export function buildLayoutSearchIndex(
  items: readonly LayoutItem[],
  appMap: ReadonlyMap<string, AppItem>,
): IndexedSearchEntry[] {
  const orderedApps = flattenAppsInLayoutOrder(items, appMap);
  const folderMap = buildAppFolderMap(items);
  return buildSearchIndex(orderedApps).map((entry) => {
    const meta = folderMap.get(entry.app.id);
    return {
      ...entry,
      folderId: meta?.folderId ?? null,
      folderName: meta?.folderName ?? null,
    };
  });
}

/**
 * 在包含文件夹内应用的布局索引上执行搜索过滤：
 * - 结果平铺返回，保留所属文件夹名称以便界面展示小标签；
 * - 匹配规则与前缀优先排序与 `filterIndexedApps` 完全一致。
 */
export function filterLayoutSearchEntries(
  indexed: readonly IndexedSearchEntry[],
  rawQuery: string,
): SearchResultItem[] {
  const trimmedLower = rawQuery.trim().toLowerCase();
  const compactQuery = trimmedLower.replace(/[\s']/g, "");
  if (!compactQuery) {
    return indexed.map((entry) => ({
      app: entry.app,
      folderId: entry.folderId,
      folderName: entry.folderName,
    }));
  }

  const isChineseQuery = CJK_REGEX.test(compactQuery);
  const prefixMatches: SearchResultItem[] = [];
  const otherMatches: SearchResultItem[] = [];

  for (const entry of indexed) {
    const result: SearchResultItem = {
      app: entry.app,
      folderId: entry.folderId,
      folderName: entry.folderName,
    };

    if (isChineseQuery) {
      const matched =
        entry.lowerName.includes(trimmedLower) ||
        entry.compactName.includes(compactQuery);
      if (!matched) {
        continue;
      }
      const isPrefix =
        entry.lowerName.startsWith(trimmedLower) ||
        entry.compactName.startsWith(compactQuery);
      if (isPrefix) {
        prefixMatches.push(result);
      } else {
        otherMatches.push(result);
      }
      continue;
    }

    const matched =
      entry.lowerName.includes(trimmedLower) ||
      entry.compactName.includes(compactQuery) ||
      entry.fullPinyin.includes(compactQuery) ||
      entry.initials.includes(compactQuery) ||
      matchesAnyTokenStart(entry.tokens, compactQuery);
    if (!matched) {
      continue;
    }

    const isPrefix =
      entry.lowerName.startsWith(trimmedLower) ||
      entry.compactName.startsWith(compactQuery) ||
      entry.fullPinyin.startsWith(compactQuery) ||
      entry.initials.startsWith(compactQuery) ||
      matchesTokensAt(entry.tokens, 0, compactQuery);
    if (isPrefix) {
      prefixMatches.push(result);
    } else {
      otherMatches.push(result);
    }
  }

  return [...prefixMatches, ...otherMatches];
}

/** 便捷封装：对应用数组执行拼音/名称过滤。 */
export function filterAppsByName(
  apps: readonly AppItem[],
  query: string,
): AppItem[] {
  return filterIndexedApps(buildSearchIndex(apps), query);
}

/** 按 Esc 时的决策：搜索框有内容先清空，内容为空则隐藏窗口。 */
export function resolveEscapeAction(searchQuery: string): EscapeAction {
  return searchQuery.length > 0 ? "clear" : "hide";
}

export function formatErrorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
}

export function createLaunchSuccessToast(appName: string): LaunchToast {
  return {
    kind: "success",
    message: `已启动：${appName}`,
  };
}

export function createLaunchErrorToast(error: unknown): LaunchToast {
  return {
    kind: "error",
    message: `启动失败：${formatErrorMessage(error)}`,
  };
}

/** 仅向后端传递应用编号 id，并返回对应的成功/失败提示模型。 */
export async function launchAppWithFeedback(
  app: Pick<AppItem, "id" | "name">,
  launcher: (id: string) => Promise<void>,
): Promise<LaunchToast> {
  try {
    await launcher(app.id);
    return createLaunchSuccessToast(app.name);
  } catch (err) {
    return createLaunchErrorToast(err);
  }
}

export interface AutostartToggleResult {
  enabled: boolean;
  toast: LaunchToast;
}

/** 切换开机自启状态；后端失败时自动回滚到原状态并返回错误提示。 */
export async function toggleAutostartWithRollback(
  currentEnabled: boolean,
  nextEnabled: boolean,
  setter: (enabled: boolean) => Promise<boolean>,
): Promise<AutostartToggleResult> {
  try {
    const actual = await setter(nextEnabled);
    return {
      enabled: actual,
      toast: {
        kind: "success",
        message: actual ? "已开启开机自启" : "已关闭开机自启",
      },
    };
  } catch (err) {
    return {
      enabled: currentEnabled,
      toast: {
        kind: "error",
        message: `设置开机自启失败：${formatErrorMessage(err)}`,
      },
    };
  }
}
