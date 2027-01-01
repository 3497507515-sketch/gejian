import { computed, onBeforeUnmount, ref, type Ref } from "vue";
import {
  type TileSlotRect,
  hasExceededDragThreshold,
  resolveDropIntent,
} from "../drag";
import type { LayoutItem } from "../ipc";
import { reorderTopLevelItems } from "../layout";
import {
  resolveCrossPageDropIndex,
  resolvePageEntryGlobalIndex,
} from "../pagination";

export const MERGE_INNER_RATIO = 0.5;
export const REORDER_EDGE_DWELL_MS = 180;
export const EDGE_FLIP_ZONE_PX = 64;
export const EDGE_FLIP_DWELL_MS = 600;
const PAGE_SETTLE_DELAY_MS = 260;

export interface TopLevelDragOptions {
  layout: Ref<LayoutItem[]>;
  canDrag: Ref<boolean>;
  currentPage: Ref<number>;
  pageCount: Ref<number>;
  pageSize: Ref<number>;
  pagesStageRef: Ref<HTMLElement | null>;
  prefersReducedMotion: () => boolean;
  onRequestPageFlip: (targetPage: number) => void;
  onCommitReorder: (
    nextLayout: LayoutItem[],
    previousLayout: LayoutItem[],
    previousPage: number,
  ) => Promise<void> | void;
  onMergeDrop: (
    draggedAppId: string,
    targetId: string,
    previousLayout: LayoutItem[],
    previousPage: number,
  ) => Promise<void> | void;
}

interface PendingPointer {
  pointerId: number;
  item: LayoutItem;
  startX: number;
  startY: number;
  offsetX: number;
  offsetY: number;
  tileWidth: number;
  tileHeight: number;
}

function cloneLayout(items: readonly LayoutItem[]): LayoutItem[] {
  return items.map((item) =>
    item.type === "folder"
      ? { ...item, children: [...item.children] }
      : { ...item },
  );
}

function layoutsOrderEqual(
  a: readonly LayoutItem[],
  b: readonly LayoutItem[],
): boolean {
  if (a.length !== b.length) {
    return false;
  }
  for (let i = 0; i < a.length; i += 1) {
    if (a[i].type !== b[i].type || a[i].id !== b[i].id) {
      return false;
    }
  }
  return true;
}

/**
 * 分页全屏网格 Pointer Events 拖拽组合式逻辑：
 * - 移动超过 5px 才进入拖拽，避免误触点击启动；
 * - 拖拽应用时：经过目标中心热区（50%）高亮提示合并，边缘区通过 180ms 缓冲避免想合并却让位；
 * - 拖拽文件夹时：禁止合并，即时平滑让位重排；
 * - 拖拽靠近屏幕左右边缘（64px）停留 0.6s 自动翻页，并在新页重新建立槽位快照以支持跨页落位与跨页合并；
 * - 按 Esc 取消拖拽并还原原布局与原页码。
 */
export function useGridDrag(options: TopLevelDragOptions) {
  const draggingId = ref<string | null>(null);
  const draggingKind = ref<"app" | "folder" | null>(null);
  const mergeTargetId = ref<string | null>(null);
  const edgeFlipZone = ref<"prev" | "next" | null>(null);
  const dragGhostX = ref(0);
  const dragGhostY = ref(0);
  const dragGhostWidth = ref(128);
  const dragGhostHeight = ref(128);

  let pendingPointer: PendingPointer | null = null;
  let layoutBeforeDrag: LayoutItem[] = [];
  let pageBeforeDrag = 0;
  let activePageSlots: Omit<TileSlotRect, "id">[] = [];
  let lastPointerClientX = 0;
  let lastPointerClientY = 0;
  let pendingReorderTimer: number | undefined;
  let pendingReorderGlobalIndex: number | null = null;
  let edgeFlipTimer: number | undefined;
  let edgeFlipDirection: "prev" | "next" | null = null;
  let pageSettleTimer: number | undefined;
  let isWaitingPageSettle = false;
  let suppressNextClick = false;

  const isDragging = computed(() => draggingId.value !== null);

  const draggedItem = computed<LayoutItem | null>(() => {
    if (!draggingId.value) {
      return null;
    }
    return (
      options.layout.value.find((item) => item.id === draggingId.value) ?? null
    );
  });

  function clearPendingReorder() {
    if (pendingReorderTimer !== undefined) {
      window.clearTimeout(pendingReorderTimer);
      pendingReorderTimer = undefined;
    }
    pendingReorderGlobalIndex = null;
  }

  function clearEdgeFlipTimer() {
    if (edgeFlipTimer !== undefined) {
      window.clearTimeout(edgeFlipTimer);
      edgeFlipTimer = undefined;
    }
    edgeFlipDirection = null;
    edgeFlipZone.value = null;
  }

  function clearPageSettleTimer() {
    if (pageSettleTimer !== undefined) {
      window.clearTimeout(pageSettleTimer);
      pageSettleTimer = undefined;
    }
    isWaitingPageSettle = false;
  }

  function snapshotActivePageSlots(pageIndex = options.currentPage.value) {
    const stage = options.pagesStageRef.value;
    if (!stage) {
      activePageSlots = [];
      return;
    }
    const pageEl = stage.querySelector<HTMLElement>(
      `[data-page-index="${pageIndex}"]`,
    );
    if (!pageEl) {
      activePageSlots = [];
      return;
    }
    const tiles = pageEl.querySelectorAll<HTMLElement>(".grid-tile");
    const slots: Omit<TileSlotRect, "id">[] = [];
    tiles.forEach((el, idx) => {
      const rect = el.getBoundingClientRect();
      slots.push({
        index: idx,
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      });
    });
    activePageSlots = slots;
  }

  function commitLiveReorderGlobal(targetGlobalIndex: number) {
    const activeId = draggingId.value;
    if (!activeId) {
      return;
    }
    const currentList = options.layout.value;
    const currentIndex = currentList.findIndex((item) => item.id === activeId);
    if (
      currentIndex < 0 ||
      targetGlobalIndex < 0 ||
      targetGlobalIndex >= currentList.length ||
      targetGlobalIndex === currentIndex
    ) {
      return;
    }
    options.layout.value = reorderTopLevelItems(
      currentList,
      currentIndex,
      targetGlobalIndex,
    );
  }

  function triggerCrossPageFlip(direction: "prev" | "next") {
    const curPage = options.currentPage.value;
    const nextPage = direction === "next" ? curPage + 1 : curPage - 1;
    if (nextPage < 0 || nextPage >= options.pageCount.value) {
      clearEdgeFlipTimer();
      return;
    }

    const activeId = draggingId.value;
    if (!activeId) {
      clearEdgeFlipTimer();
      return;
    }

    clearPendingReorder();
    clearEdgeFlipTimer();
    mergeTargetId.value = null;

    const entryGlobal = resolvePageEntryGlobalIndex(
      nextPage,
      direction,
      options.pageSize.value,
      options.layout.value.length,
    );
    commitLiveReorderGlobal(entryGlobal);
    options.onRequestPageFlip(nextPage);

    // 翻页滑动期间暂停命中判定，等待滑动结束后重新采样目标页槽位坐标
    clearPageSettleTimer();
    isWaitingPageSettle = true;
    const settleDelay = options.prefersReducedMotion()
      ? 32
      : PAGE_SETTLE_DELAY_MS;
    pageSettleTimer = window.setTimeout(() => {
      pageSettleTimer = undefined;
      isWaitingPageSettle = false;
      if (!isDragging.value) {
        return;
      }
      snapshotActivePageSlots(options.currentPage.value);
      evaluatePointerPosition(lastPointerClientX, lastPointerClientY);
    }, settleDelay);
  }

  function updateEdgeFlipZone(clientX: number): boolean {
    const curPage = options.currentPage.value;
    const maxPage = options.pageCount.value - 1;

    let desired: "prev" | "next" | null = null;
    if (clientX <= EDGE_FLIP_ZONE_PX && curPage > 0) {
      desired = "prev";
    } else if (
      clientX >= window.innerWidth - EDGE_FLIP_ZONE_PX &&
      curPage < maxPage
    ) {
      desired = "next";
    }

    if (desired === null) {
      clearEdgeFlipTimer();
      return false;
    }

    // 指针停留在可翻页的屏幕边缘区时，取消普通合并/让位并启动 0.6s 翻页计时
    mergeTargetId.value = null;
    clearPendingReorder();

    if (edgeFlipDirection === desired && edgeFlipTimer !== undefined) {
      return true;
    }

    clearEdgeFlipTimer();
    edgeFlipDirection = desired;
    edgeFlipZone.value = desired;
    edgeFlipTimer = window.setTimeout(() => {
      edgeFlipTimer = undefined;
      const dir = edgeFlipDirection;
      edgeFlipDirection = null;
      edgeFlipZone.value = null;
      if (isDragging.value && dir) {
        triggerCrossPageFlip(dir);
      }
    }, EDGE_FLIP_DWELL_MS);
    return true;
  }

  function applyDropHitTest(clientX: number, clientY: number) {
    const activeId = draggingId.value;
    if (!activeId || activePageSlots.length === 0) {
      return;
    }

    const currentList = options.layout.value;
    const currentGlobalIndex = currentList.findIndex(
      (item) => item.id === activeId,
    );
    if (currentGlobalIndex < 0) {
      return;
    }

    const page = options.currentPage.value;
    const pageSize = options.pageSize.value;
    const pageStart = page * pageSize;
    const pageSlice = currentList.slice(pageStart, pageStart + pageSize);
    if (pageSlice.length === 0) {
      return;
    }

    const slotsWithIds: TileSlotRect[] = activePageSlots
      .slice(0, pageSlice.length)
      .map((slot, idx) => ({
        ...slot,
        id: pageSlice[idx].id,
        index: idx,
      }));

    if (slotsWithIds.length === 0) {
      return;
    }

    const allowFolderMerge = draggingKind.value === "app";
    const intent = resolveDropIntent(
      { x: clientX, y: clientY },
      slotsWithIds,
      activeId,
      {
        allowFolderMerge,
        mergeInnerRatio: MERGE_INNER_RATIO,
      },
    );

    if (!intent) {
      mergeTargetId.value = null;
      clearPendingReorder();
      return;
    }

    if (intent.kind === "merge-folder") {
      clearPendingReorder();
      mergeTargetId.value = intent.targetId;
      return;
    }

    mergeTargetId.value = null;

    const targetGlobalIndex = resolveCrossPageDropIndex(
      page,
      intent.targetIndex,
      pageSize,
      currentList.length,
    );

    if (targetGlobalIndex === currentGlobalIndex) {
      clearPendingReorder();
      return;
    }

    if (!allowFolderMerge) {
      clearPendingReorder();
      commitLiveReorderGlobal(targetGlobalIndex);
      return;
    }

    if (pendingReorderGlobalIndex === targetGlobalIndex) {
      return;
    }
    clearPendingReorder();
    pendingReorderGlobalIndex = targetGlobalIndex;
    pendingReorderTimer = window.setTimeout(() => {
      const targetIdx = pendingReorderGlobalIndex;
      pendingReorderTimer = undefined;
      pendingReorderGlobalIndex = null;
      if (
        isDragging.value &&
        mergeTargetId.value === null &&
        targetIdx !== null
      ) {
        commitLiveReorderGlobal(targetIdx);
      }
    }, REORDER_EDGE_DWELL_MS);
  }

  function evaluatePointerPosition(clientX: number, clientY: number) {
    if (isWaitingPageSettle) {
      return;
    }
    if (updateEdgeFlipZone(clientX)) {
      return;
    }
    applyDropHitTest(clientX, clientY);
  }

  function detachPointerListeners() {
    window.removeEventListener("pointermove", handleWindowPointerMove);
    window.removeEventListener("pointerup", handleWindowPointerUp);
    window.removeEventListener("pointercancel", handleWindowPointerCancel);
  }

  function resetDragState() {
    clearPendingReorder();
    clearEdgeFlipTimer();
    clearPageSettleTimer();
    detachPointerListeners();
    pendingPointer = null;
    draggingId.value = null;
    draggingKind.value = null;
    mergeTargetId.value = null;
    activePageSlots = [];
  }

  function cancelDrag() {
    if (!isDragging.value) {
      resetDragState();
      return;
    }
    options.layout.value = cloneLayout(layoutBeforeDrag);
    if (options.currentPage.value !== pageBeforeDrag) {
      options.onRequestPageFlip(pageBeforeDrag);
    }
    layoutBeforeDrag = [];
    resetDragState();
    suppressNextClick = true;
    window.requestAnimationFrame(() => {
      suppressNextClick = false;
    });
  }

  function handleTilePointerDown(item: LayoutItem, event: PointerEvent) {
    if (!options.canDrag.value || event.button !== 0 || !event.isPrimary) {
      return;
    }
    const tileEl = event.currentTarget as HTMLElement | null;
    if (!tileEl) {
      return;
    }
    const rect = tileEl.getBoundingClientRect();
    pendingPointer = {
      pointerId: event.pointerId,
      item,
      startX: event.clientX,
      startY: event.clientY,
      offsetX: event.clientX - rect.left,
      offsetY: event.clientY - rect.top,
      tileWidth: rect.width,
      tileHeight: rect.height,
    };
    lastPointerClientX = event.clientX;
    lastPointerClientY = event.clientY;

    window.addEventListener("pointermove", handleWindowPointerMove);
    window.addEventListener("pointerup", handleWindowPointerUp);
    window.addEventListener("pointercancel", handleWindowPointerCancel);
  }

  function handleWindowPointerMove(event: PointerEvent) {
    if (!pendingPointer || event.pointerId !== pendingPointer.pointerId) {
      return;
    }
    lastPointerClientX = event.clientX;
    lastPointerClientY = event.clientY;

    if (!isDragging.value) {
      if (
        !hasExceededDragThreshold(
          { x: pendingPointer.startX, y: pendingPointer.startY },
          { x: event.clientX, y: event.clientY },
        )
      ) {
        return;
      }

      pageBeforeDrag = options.currentPage.value;
      snapshotActivePageSlots(pageBeforeDrag);
      layoutBeforeDrag = cloneLayout(options.layout.value);
      draggingId.value = pendingPointer.item.id;
      draggingKind.value = pendingPointer.item.type;
      dragGhostWidth.value = pendingPointer.tileWidth;
      dragGhostHeight.value = pendingPointer.tileHeight;
      suppressNextClick = true;
    }

    event.preventDefault();
    dragGhostX.value = event.clientX - pendingPointer.offsetX;
    dragGhostY.value = event.clientY - pendingPointer.offsetY;
    evaluatePointerPosition(event.clientX, event.clientY);
  }

  async function handleWindowPointerUp(event: PointerEvent) {
    if (!pendingPointer || event.pointerId !== pendingPointer.pointerId) {
      return;
    }
    const wasDragging = isDragging.value;
    const activeId = draggingId.value;
    const activeKind = draggingKind.value;
    const activeMergeTarget = mergeTargetId.value;
    const queuedReorderIdx = pendingReorderGlobalIndex;
    const previousLayout = layoutBeforeDrag;
    const previousPage = pageBeforeDrag;
    layoutBeforeDrag = [];

    if (
      wasDragging &&
      activeMergeTarget === null &&
      queuedReorderIdx !== null
    ) {
      commitLiveReorderGlobal(queuedReorderIdx);
    }

    const currentAfterDrop = cloneLayout(options.layout.value);
    resetDragState();

    if (!wasDragging || !activeId) {
      return;
    }

    suppressNextClick = true;
    window.requestAnimationFrame(() => {
      suppressNextClick = false;
    });

    if (activeKind === "app" && activeMergeTarget) {
      options.layout.value = cloneLayout(previousLayout);
      await options.onMergeDrop(
        activeId,
        activeMergeTarget,
        previousLayout,
        previousPage,
      );
      return;
    }

    if (!layoutsOrderEqual(currentAfterDrop, previousLayout)) {
      await options.onCommitReorder(
        currentAfterDrop,
        previousLayout,
        previousPage,
      );
    }
  }

  function handleWindowPointerCancel(event: PointerEvent) {
    if (!pendingPointer || event.pointerId !== pendingPointer.pointerId) {
      return;
    }
    cancelDrag();
  }

  function consumeSuppressedClick(): boolean {
    if (isDragging.value || suppressNextClick) {
      suppressNextClick = false;
      return true;
    }
    return false;
  }

  onBeforeUnmount(() => {
    resetDragState();
  });

  return {
    draggingId,
    draggingKind,
    mergeTargetId,
    edgeFlipZone,
    dragGhostX,
    dragGhostY,
    dragGhostWidth,
    dragGhostHeight,
    isDragging,
    draggedItem,
    handleTilePointerDown,
    cancelDrag,
    resetDragState,
    consumeSuppressedClick,
  };
}
