import type { IconSize } from "./ipc";

export interface PageGridMetrics {
  tileWidth: number;
  tileHeight: number;
  gapX: number;
  gapY: number;
  iconPx: number;
  minCols: number;
  minRows: number;
  maxCols?: number;
  maxRows?: number;
}

export interface PageGridLayout {
  cols: number;
  rows: number;
  pageSize: number;
}

export const ICON_SIZE_PRESETS: Record<IconSize, PageGridMetrics> = {
  64: {
    tileWidth: 96,
    tileHeight: 100,
    gapX: 18,
    gapY: 16,
    iconPx: 44,
    minCols: 2,
    minRows: 1,
    maxCols: 10,
    maxRows: 7,
  },
  80: {
    tileWidth: 112,
    tileHeight: 114,
    gapX: 22,
    gapY: 20,
    iconPx: 52,
    minCols: 2,
    minRows: 1,
    maxCols: 9,
    maxRows: 6,
  },
  96: {
    tileWidth: 128,
    tileHeight: 128,
    gapX: 28,
    gapY: 24,
    iconPx: 60,
    minCols: 2,
    minRows: 1,
    maxCols: 8,
    maxRows: 5,
  },
  112: {
    tileWidth: 148,
    tileHeight: 148,
    gapX: 32,
    gapY: 26,
    iconPx: 72,
    minCols: 2,
    minRows: 1,
    maxCols: 7,
    maxRows: 4,
  },
};

export const DEFAULT_PAGE_GRID_METRICS: PageGridMetrics = ICON_SIZE_PRESETS[96];

/** 根据设置的图标大小档位返回对应的固定单元格尺寸、图标渲染尺寸与行列上限。 */
export function getPageGridMetricsForIconSize(
  iconSize: number,
): PageGridMetrics {
  if (iconSize === 64 || iconSize === 80 || iconSize === 96 || iconSize === 112) {
    return ICON_SIZE_PRESETS[iconSize];
  }
  return DEFAULT_PAGE_GRID_METRICS;
}

function sanitizePageSize(pageSize: number): number {
  if (!Number.isFinite(pageSize) || pageSize < 1) {
    return 1;
  }
  return Math.floor(pageSize);
}

/**
 * 根据网格可用宽高与固定图标尺寸/间距计算每页行列数与容量。
 */
export function computePageGridLayout(
  availableWidth: number,
  availableHeight: number,
  metrics: PageGridMetrics = DEFAULT_PAGE_GRID_METRICS,
): PageGridLayout {
  const safeWidth = Number.isFinite(availableWidth)
    ? Math.max(0, availableWidth)
    : 0;
  const safeHeight = Number.isFinite(availableHeight)
    ? Math.max(0, availableHeight)
    : 0;

  const rawCols = Math.floor(
    (safeWidth + metrics.gapX) / (metrics.tileWidth + metrics.gapX),
  );
  const rawRows = Math.floor(
    (safeHeight + metrics.gapY) / (metrics.tileHeight + metrics.gapY),
  );

  const minCols = Math.max(1, Math.floor(metrics.minCols));
  const minRows = Math.max(1, Math.floor(metrics.minRows));
  const maxCols =
    metrics.maxCols !== undefined
      ? Math.max(minCols, Math.floor(metrics.maxCols))
      : Number.POSITIVE_INFINITY;
  const maxRows =
    metrics.maxRows !== undefined
      ? Math.max(minRows, Math.floor(metrics.maxRows))
      : Number.POSITIVE_INFINITY;

  const cols = Math.max(minCols, Math.min(rawCols, maxCols));
  const rows = Math.max(minRows, Math.min(rawRows, maxRows));

  return {
    cols,
    rows,
    pageSize: cols * rows,
  };
}

/** 计算总页数（空列表返回 1 页以保证页码始终合法）。 */
export function getPageCount(totalItems: number, pageSize: number): number {
  const safeSize = sanitizePageSize(pageSize);
  if (totalItems <= 0) {
    return 1;
  }
  return Math.ceil(totalItems / safeSize);
}

/**
 * 将当前页码钳制到 `[0, pageCount - 1]`：
 * 当最后一页最后一项被移走/合并导致空页时自动回退到上一页。
 */
export function clampPageIndex(
  page: number,
  totalItems: number,
  pageSize: number,
): number {
  const maxPage = getPageCount(totalItems, pageSize) - 1;
  if (!Number.isFinite(page)) {
    return 0;
  }
  return Math.max(0, Math.min(Math.floor(page), maxPage));
}

/** 按每页容量将条目切分为多页二维数组。 */
export function paginateItems<T>(
  items: readonly T[],
  pageSize: number,
): T[][] {
  const safeSize = sanitizePageSize(pageSize);
  if (items.length === 0) {
    return [[]];
  }
  const pages: T[][] = [];
  for (let start = 0; start < items.length; start += safeSize) {
    pages.push(items.slice(start, start + safeSize));
  }
  return pages;
}

/** 获取指定页（经合法钳制）的条目切片。 */
export function sliceItemsForPage<T>(
  items: readonly T[],
  page: number,
  pageSize: number,
): T[] {
  const safeSize = sanitizePageSize(pageSize);
  const clamped = clampPageIndex(page, items.length, safeSize);
  const start = clamped * safeSize;
  return items.slice(start, start + safeSize);
}

/**
 * 窗口尺寸或 DPI 变化引起每页容量变更时，根据当前页首项的全局序号换算新页码，
 * 尽量保持用户停留在同一批图标附近。
 */
export function reconcilePageAfterResize(
  currentPage: number,
  oldPageSize: number,
  newPageSize: number,
  totalItems: number,
): number {
  const safeOld = sanitizePageSize(oldPageSize);
  const safeNew = sanitizePageSize(newPageSize);
  const safeCurrent = clampPageIndex(currentPage, totalItems, safeOld);
  const anchorGlobalIndex = safeCurrent * safeOld;
  return clampPageIndex(
    Math.floor(anchorGlobalIndex / safeNew),
    totalItems,
    safeNew,
  );
}

/**
 * 跨页拖拽落点换算：将目标页内的局部索引换算为顶层全局索引，
 * 自动处理不满尾页越界钳制。
 */
export function resolveCrossPageDropIndex(
  targetPage: number,
  localIndex: number,
  pageSize: number,
  totalItems: number,
): number {
  if (totalItems <= 0) {
    return 0;
  }
  const safeSize = sanitizePageSize(pageSize);
  const safePage = clampPageIndex(targetPage, totalItems, safeSize);
  const safeLocal = Number.isFinite(localIndex)
    ? Math.max(0, Math.min(Math.floor(localIndex), safeSize - 1))
    : 0;
  return Math.min(safePage * safeSize + safeLocal, totalItems - 1);
}

/**
 * 拖拽跨页翻页时的占位落入全局索引：
 * - 向右翻到下一页时落在目标页第 1 格；
 * - 向左翻到上一页时落在目标页最后 1 格。
 */
export function resolvePageEntryGlobalIndex(
  targetPage: number,
  direction: "prev" | "next",
  pageSize: number,
  totalItems: number,
): number {
  if (totalItems <= 0) {
    return 0;
  }
  const safeSize = sanitizePageSize(pageSize);
  const safePage = clampPageIndex(targetPage, totalItems, safeSize);
  const rawIndex =
    direction === "next"
      ? safePage * safeSize
      : (safePage + 1) * safeSize - 1;
  return Math.max(0, Math.min(rawIndex, totalItems - 1));
}

/** 根据滚轮/触控板事件增量判定翻页方向（支持纵向滚轮与横向双指滑动）。 */
export function resolveWheelPageStep(
  deltaX: number,
  deltaY: number,
  threshold = 10,
): -1 | 0 | 1 {
  const dominant =
    Math.abs(deltaX) >= Math.abs(deltaY) ? deltaX : deltaY;
  if (dominant > threshold) {
    return 1;
  }
  if (dominant < -threshold) {
    return -1;
  }
  return 0;
}
