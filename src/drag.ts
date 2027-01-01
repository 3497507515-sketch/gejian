export const DRAG_THRESHOLD_PX = 5;

export interface Point {
  x: number;
  y: number;
}

export interface TileSlotRect {
  id: string;
  index: number;
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * 落点意图：
 * - `reorder`：阶段 2a 拖拽重排落位；
 * - `merge-folder`：为阶段 2b「拖到图标中心合并文件夹」预留扩展点。
 */
export type DropIntent =
  | { kind: "reorder"; targetIndex: number }
  | { kind: "merge-folder"; targetId: string; targetIndex: number };

export interface ResolveDropOptions {
  allowFolderMerge?: boolean;
  mergeInnerRatio?: number;
}

/** 判断指针移动距离是否超过拖拽阈值（严格大于 5px 才进入拖拽，避免误触点击启动）。 */
export function hasExceededDragThreshold(
  start: Point,
  current: Point,
  thresholdPx = DRAG_THRESHOLD_PX,
): boolean {
  return Math.hypot(current.x - start.x, current.y - start.y) > thresholdPx;
}

/** 不可变重排数组：将 `fromIndex` 元素移动到 `toIndex`。 */
export function reorderList<T>(
  items: readonly T[],
  fromIndex: number,
  toIndex: number,
): T[] {
  if (
    fromIndex === toIndex ||
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= items.length ||
    toIndex >= items.length
  ) {
    return [...items];
  }
  const next = [...items];
  const [moved] = next.splice(fromIndex, 1);
  next.splice(toIndex, 0, moved);
  return next;
}

/**
 * 独立可测的网格落点判定函数：
 * 1. 若指针落在某个格子内，当 `allowFolderMerge` 开启且落在非自身中心热区时返回 `merge-folder`（2b 扩展点），
 *    否则返回该格子的 `reorder` 目标索引；
 * 2. 若指针落在格子间隙或网格外沿，取欧氏距离最近的格子中心作为落位索引。
 */
export function resolveDropIntent(
  pointer: Point,
  slots: readonly TileSlotRect[],
  draggingId: string,
  options?: ResolveDropOptions,
): DropIntent | null {
  if (slots.length === 0) {
    return null;
  }

  const allowMerge = options?.allowFolderMerge === true;
  const ratio = Math.min(Math.max(options?.mergeInnerRatio ?? 0.5, 0.1), 0.9);

  for (const slot of slots) {
    const right = slot.left + slot.width;
    const bottom = slot.top + slot.height;
    if (
      pointer.x >= slot.left &&
      pointer.x <= right &&
      pointer.y >= slot.top &&
      pointer.y <= bottom
    ) {
      if (allowMerge && slot.id !== draggingId) {
        const insetX = (slot.width * (1 - ratio)) / 2;
        const insetY = (slot.height * (1 - ratio)) / 2;
        if (
          pointer.x >= slot.left + insetX &&
          pointer.x <= right - insetX &&
          pointer.y >= slot.top + insetY &&
          pointer.y <= bottom - insetY
        ) {
          return {
            kind: "merge-folder",
            targetId: slot.id,
            targetIndex: slot.index,
          };
        }
      }
      return { kind: "reorder", targetIndex: slot.index };
    }
  }

  let bestIndex = slots[0].index;
  let bestDistSq = Number.POSITIVE_INFINITY;
  for (const slot of slots) {
    const cx = slot.left + slot.width / 2;
    const cy = slot.top + slot.height / 2;
    const dx = pointer.x - cx;
    const dy = pointer.y - cy;
    const distSq = dx * dx + dy * dy;
    if (distSq < bestDistSq) {
      bestDistSq = distSq;
      bestIndex = slot.index;
    }
  }

  return { kind: "reorder", targetIndex: bestIndex };
}

/**
 * 根据指针坐标和现有顶层网格格子，计算拖出文件夹后的建议顶层插入索引：
 * 找到欧氏距离最近的格子，指针在其中心右侧则插在后一位，否则插在该位。
 */
export function resolveDropInsertIndex(
  pointer: Point,
  slots: readonly TileSlotRect[],
): number {
  if (slots.length === 0) {
    return 0;
  }

  let bestSlot = slots[0];
  let bestDistSq = Number.POSITIVE_INFINITY;
  for (const slot of slots) {
    const cx = slot.left + slot.width / 2;
    const cy = slot.top + slot.height / 2;
    const dx = pointer.x - cx;
    const dy = pointer.y - cy;
    const distSq = dx * dx + dy * dy;
    if (distSq < bestDistSq) {
      bestDistSq = distSq;
      bestSlot = slot;
    }
  }

  const centerX = bestSlot.left + bestSlot.width / 2;
  return pointer.x > centerX ? bestSlot.index + 1 : bestSlot.index;
}

/** 计算拖拽靠近视口上下边缘时的单帧自动滚动步长（像素）。 */
export function computeAutoScrollDelta(
  pointerY: number,
  viewportTop: number,
  viewportBottom: number,
  edgeZonePx = 64,
  maxStepPx = 14,
): number {
  if (edgeZonePx <= 0 || viewportBottom <= viewportTop) {
    return 0;
  }
  const topThreshold = viewportTop + edgeZonePx;
  if (pointerY < topThreshold) {
    const ratio = Math.min(1, (topThreshold - pointerY) / edgeZonePx);
    return -Math.ceil(ratio * maxStepPx);
  }
  const bottomThreshold = viewportBottom - edgeZonePx;
  if (pointerY > bottomThreshold) {
    const ratio = Math.min(1, (pointerY - bottomThreshold) / edgeZonePx);
    return Math.ceil(ratio * maxStepPx);
  }
  return 0;
}
