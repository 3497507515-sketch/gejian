<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import {
  type LaunchToast,
  buildLayoutSearchIndex,
  filterLayoutSearchEntries,
  formatErrorMessage,
  launchAppWithFeedback,
  resolveEscapeAction,
  toggleAutostartWithRollback,
} from "./apps";
import AppTile from "./components/AppTile.vue";
import FolderOverlay from "./components/FolderOverlay.vue";
import FolderTile from "./components/FolderTile.vue";
import SettingsOverlay from "./components/SettingsOverlay.vue";
import { useGridDrag } from "./composables/useGridDrag";
import { type TileSlotRect, resolveDropInsertIndex } from "./drag";
import {
  type AppItem,
  type AppStatus,
  type LayoutFolderItem,
  type LayoutItem,
  type PartialSettings,
  type ScanStats,
  type SettingsData,
  getAppStatus,
  hideWindow,
  launchApp,
  listApps,
  listenAutostartChanged,
  listenHideRequested,
  listenHotkeyToggle,
  listenWindowShown,
  rescanApps,
  saveLayout,
  setAutostart,
  updateSettings,
} from "./ipc";
import {
  addAppToFolder,
  createFolderFromApps,
  findFolderById,
  removeAppFromFolder,
  renameFolder,
} from "./layout";
import {
  clampPageIndex,
  computePageGridLayout,
  getPageCount,
  getPageGridMetricsForIconSize,
  paginateItems,
  reconcilePageAfterResize,
  resolveWheelPageStep,
} from "./pagination";
import {
  DEFAULT_BACKGROUND_EFFECT,
  DEFAULT_HIDE_ON_LAUNCH,
  DEFAULT_HOTKEY,
  DEFAULT_ICON_SIZE,
  formatHotkeyDisplay,
  validatePartialSettings,
} from "./settings";

const SHOW_HIDE_ANIM_MS = 180;
const PAGE_SLIDE_LOCK_MS = 260;

const apps = ref<AppItem[]>([]);
const layout = ref<LayoutItem[]>([]);
const stats = ref<ScanStats | null>(null);
const appStatus = ref<AppStatus | null>(null);
const settings = ref<SettingsData>({
  schema_version: 2,
  hotkey: DEFAULT_HOTKEY,
  icon_size: DEFAULT_ICON_SIZE,
  background_effect: DEFAULT_BACKGROUND_EFFECT,
  hide_on_launch: DEFAULT_HIDE_ON_LAUNCH,
});
const settingsSaving = ref(false);
const settingsOpen = ref(false);
const isRecordingHotkey = ref(false);
const autostartEnabled = ref(false);
const autostartBusy = ref(false);
const searchQuery = ref("");
const searchInputRef = ref<HTMLInputElement | null>(null);
const pagesStageRef = ref<HTMLElement | null>(null);
const folderOverlayRef = ref<InstanceType<typeof FolderOverlay> | null>(null);
const settingsOverlayRef = ref<InstanceType<typeof SettingsOverlay> | null>(
  null,
);

const openFolderId = ref<string | null>(null);
const autoFocusFolderName = ref(false);

const loading = ref(true);
const rescanning = ref(false);
const loadError = ref<string | null>(null);
const toast = ref<LaunchToast | null>(null);

// 全屏显现/隐藏过渡状态
const stageVisible = ref(true);
let hideAnimTimer: number | undefined;
let isHiding = false;
let blankPointerDown = false;

// 分页与容器尺寸状态
const stageWidth = ref(
  typeof window !== "undefined" ? window.innerWidth : 1280,
);
const stageHeight = ref(
  typeof window !== "undefined" ? Math.max(360, window.innerHeight - 170) : 640,
);
const browsePage = ref(0);
const searchPage = ref(0);
const savedBrowsePageBeforeSearch = ref(0);
const isPageAnimating = ref(false);

let pageAnimTimer: number | undefined;
let toastTimer: number | undefined;
let stageResizeObserver: ResizeObserver | null = null;

function prefersReducedMotion(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

const appMap = computed<Map<string, AppItem>>(() => {
  const map = new Map<string, AppItem>();
  for (const app of apps.value) {
    map.set(app.id, app);
  }
  return map;
});

const indexedEntries = computed(() =>
  buildLayoutSearchIndex(layout.value, appMap.value),
);

const searchResults = computed(() =>
  filterLayoutSearchEntries(indexedEntries.value, searchQuery.value),
);

const isSearching = computed(() => searchQuery.value.trim().length > 0);
const isBusy = computed(() => loading.value || rescanning.value);

const backgroundEffectClass = computed(() => {
  const effect = appStatus.value?.background_effect;
  if (effect === "acrylic") {
    return "effect-acrylic";
  }
  if (effect === "mica") {
    return "effect-mica";
  }
  return "effect-fallback";
});

const activeFolder = computed<LayoutFolderItem | null>(() => {
  if (!openFolderId.value) {
    return null;
  }
  return findFolderById(layout.value, openFolderId.value);
});

const gridMetrics = computed(() =>
  getPageGridMetricsForIconSize(settings.value.icon_size),
);

const gridLayout = computed(() => {
  const sideMargin = Math.max(72, Math.min(180, stageWidth.value * 0.1));
  const availableWidth = Math.max(0, stageWidth.value - sideMargin * 2);
  const availableHeight = Math.max(0, stageHeight.value - 24);
  return computePageGridLayout(
    availableWidth,
    availableHeight,
    gridMetrics.value,
  );
});

const pageSize = computed(() => gridLayout.value.pageSize);

const browsePages = computed(() =>
  paginateItems(layout.value, pageSize.value),
);
const browsePageCount = computed(() =>
  getPageCount(layout.value.length, pageSize.value),
);

const searchPages = computed(() =>
  paginateItems(searchResults.value, pageSize.value),
);
const searchPageCount = computed(() =>
  getPageCount(searchResults.value.length, pageSize.value),
);

const activePage = computed(() =>
  isSearching.value ? searchPage.value : browsePage.value,
);
const activePageCount = computed(() =>
  isSearching.value ? searchPageCount.value : browsePageCount.value,
);

const pageGridStyle = computed(() => {
  const { tileWidth, tileHeight, gapX, gapY } = gridMetrics.value;
  const { cols, rows } = gridLayout.value;
  return {
    gridTemplateColumns: `repeat(${cols}, ${tileWidth}px)`,
    gridAutoRows: `${tileHeight}px`,
    columnGap: `${gapX}px`,
    rowGap: `${gapY}px`,
    minHeight: `${rows * tileHeight + Math.max(0, rows - 1) * gapY}px`,
  };
});

const canDrag = computed(
  () =>
    !isSearching.value &&
    !isBusy.value &&
    !settingsOpen.value &&
    activeFolder.value === null &&
    layout.value.length > 1,
);

watch(isSearching, (searching, prev) => {
  if (searching && !prev) {
    savedBrowsePageBeforeSearch.value = browsePage.value;
    searchPage.value = 0;
  } else if (!searching && prev) {
    browsePage.value = clampPageIndex(
      savedBrowsePageBeforeSearch.value,
      layout.value.length,
      pageSize.value,
    );
  }
});

watch(searchQuery, () => {
  if (isSearching.value) {
    searchPage.value = 0;
  }
});

watch(pageSize, (nextSize, prevSize) => {
  if (!prevSize || nextSize === prevSize) {
    return;
  }
  browsePage.value = reconcilePageAfterResize(
    browsePage.value,
    prevSize,
    nextSize,
    layout.value.length,
  );
  searchPage.value = reconcilePageAfterResize(
    searchPage.value,
    prevSize,
    nextSize,
    searchResults.value.length,
  );
});

watch(
  () => layout.value.length,
  (len) => {
    browsePage.value = clampPageIndex(browsePage.value, len, pageSize.value);
  },
);

watch(
  () => searchResults.value.length,
  (len) => {
    searchPage.value = clampPageIndex(searchPage.value, len, pageSize.value);
  },
);

function cloneLayout(items: readonly LayoutItem[]): LayoutItem[] {
  return items.map((item) =>
    item.type === "folder"
      ? { ...item, children: [...item.children] }
      : { ...item },
  );
}

function measureStageBounds() {
  const el = pagesStageRef.value;
  if (!el) {
    return;
  }
  const rect = el.getBoundingClientRect();
  if (rect.width > 0 && rect.height > 0) {
    stageWidth.value = rect.width;
    stageHeight.value = rect.height;
  }
}

function goToPage(
  targetPage: number,
  options?: { bypassLock?: boolean; instant?: boolean },
) {
  if (!options?.bypassLock && isPageAnimating.value) {
    return;
  }
  const maxIdx = activePageCount.value - 1;
  const clamped = Math.max(0, Math.min(Math.floor(targetPage), maxIdx));
  if (clamped === activePage.value) {
    return;
  }

  if (isSearching.value) {
    searchPage.value = clamped;
  } else {
    browsePage.value = clamped;
  }

  if (options?.instant || prefersReducedMotion()) {
    return;
  }

  isPageAnimating.value = true;
  if (pageAnimTimer !== undefined) {
    window.clearTimeout(pageAnimTimer);
  }
  pageAnimTimer = window.setTimeout(() => {
    isPageAnimating.value = false;
    pageAnimTimer = undefined;
  }, PAGE_SLIDE_LOCK_MS);
}

function cancelPendingHide() {
  if (hideAnimTimer !== undefined) {
    window.clearTimeout(hideAnimTimer);
    hideAnimTimer = undefined;
  }
  isHiding = false;
}

function playShowAnimation() {
  cancelPendingHide();
  if (prefersReducedMotion()) {
    stageVisible.value = true;
    return;
  }
  stageVisible.value = false;
  window.requestAnimationFrame(() => {
    window.requestAnimationFrame(() => {
      stageVisible.value = true;
    });
  });
}

function requestAnimatedHide() {
  if (isHiding) {
    return;
  }
  if (gridDrag.isDragging.value) {
    gridDrag.cancelDrag();
  }
  closeSettingsOverlay();
  closeFolderOverlay();

  if (prefersReducedMotion()) {
    void hideWindow().catch((err) => {
      showToast({
        kind: "error",
        message: `隐藏窗口失败：${formatErrorMessage(err)}`,
      });
    });
    return;
  }

  isHiding = true;
  stageVisible.value = false;
  hideAnimTimer = window.setTimeout(() => {
    hideAnimTimer = undefined;
    isHiding = false;
    void hideWindow().catch((err) => {
      stageVisible.value = true;
      showToast({
        kind: "error",
        message: `隐藏窗口失败：${formatErrorMessage(err)}`,
      });
    });
  }, SHOW_HIDE_ANIM_MS);
}

function getFolderPreviewApps(folder: LayoutFolderItem): AppItem[] {
  const result: AppItem[] = [];
  for (const id of folder.children) {
    const app = appMap.value.get(id);
    if (app) {
      result.push(app);
      if (result.length >= 4) {
        break;
      }
    }
  }
  return result;
}

function showToast(next: LaunchToast) {
  toast.value = next;
  if (toastTimer !== undefined) {
    window.clearTimeout(toastTimer);
  }
  const durationMs = next.kind === "success" ? 2500 : 4500;
  toastTimer = window.setTimeout(() => {
    toast.value = null;
    toastTimer = undefined;
  }, durationMs);
}

async function persistLayoutChange(
  nextLayout: LayoutItem[],
  previousLayout: LayoutItem[],
  errorPrefix: string,
  rollbackPage?: number,
): Promise<boolean> {
  layout.value = nextLayout;
  try {
    await saveLayout(nextLayout);
    return true;
  } catch (err) {
    layout.value = previousLayout;
    if (rollbackPage !== undefined) {
      browsePage.value = clampPageIndex(
        rollbackPage,
        previousLayout.length,
        pageSize.value,
      );
    }
    showToast({
      kind: "error",
      message: `${errorPrefix}：${formatErrorMessage(err)}`,
    });
    return false;
  }
}

const gridDrag = useGridDrag({
  layout,
  canDrag,
  currentPage: browsePage,
  pageCount: browsePageCount,
  pageSize,
  pagesStageRef,
  prefersReducedMotion,
  onRequestPageFlip(targetPage) {
    goToPage(targetPage, { bypassLock: true });
  },
  async onCommitReorder(nextLayout, previousLayout, previousPage) {
    await persistLayoutChange(
      nextLayout,
      previousLayout,
      "保存排序失败",
      previousPage,
    );
  },
  async onMergeDrop(draggedAppId, targetId, previousLayout, previousPage) {
    const targetItem = previousLayout.find((item) => item.id === targetId);
    if (!targetItem) {
      return;
    }

    if (targetItem.type === "app") {
      const created = createFolderFromApps(
        previousLayout,
        draggedAppId,
        targetId,
      );
      if (!created) {
        return;
      }
      const saved = await persistLayoutChange(
        created.items,
        previousLayout,
        "创建文件夹失败",
        previousPage,
      );
      if (saved) {
        const folderIdx = created.items.findIndex(
          (item) => item.id === created.folderId,
        );
        if (folderIdx >= 0) {
          browsePage.value = clampPageIndex(
            Math.floor(folderIdx / pageSize.value),
            created.items.length,
            pageSize.value,
          );
        }
        autoFocusFolderName.value = true;
        openFolderId.value = created.folderId;
      }
      return;
    }

    const added = addAppToFolder(previousLayout, draggedAppId, targetItem.id);
    if (!added) {
      return;
    }
    const saved = await persistLayoutChange(
      added,
      previousLayout,
      "加入文件夹失败",
      previousPage,
    );
    if (saved) {
      const folderIdx = added.findIndex((item) => item.id === targetItem.id);
      if (folderIdx >= 0) {
        browsePage.value = clampPageIndex(
          Math.floor(folderIdx / pageSize.value),
          added.length,
          pageSize.value,
        );
      }
      const appName = appMap.value.get(draggedAppId)?.name ?? "应用";
      showToast({
        kind: "success",
        message: `已将「${appName}」加入「${targetItem.name}」`,
      });
    }
  },
});

const isDragging = gridDrag.isDragging;

const draggedGhostApp = computed<AppItem | null>(() => {
  const item = gridDrag.draggedItem.value;
  if (!item || item.type !== "app") {
    return null;
  }
  return appMap.value.get(item.id) ?? null;
});

const draggedGhostFolder = computed<LayoutFolderItem | null>(() => {
  const item = gridDrag.draggedItem.value;
  if (!item || item.type !== "folder") {
    return null;
  }
  return item;
});

const hotkeyWarning = computed(() => {
  if (!appStatus.value || appStatus.value.hotkey_registered) {
    return null;
  }
  return `快捷键注册失败（${formatHotkeyDisplay(appStatus.value.hotkey)}），可能被其他软件占用；可通过系统托盘呼出或在设置中更换`;
});

const settingsWarnings = computed(
  () => appStatus.value?.settings_warnings ?? [],
);

const hasSettingsAlert = computed(
  () => hotkeyWarning.value !== null || settingsWarnings.value.length > 0,
);

const ghostMiniIconPx = computed(() =>
  Math.max(15, Math.round(gridMetrics.value.iconPx * 0.36)),
);

const summaryText = computed(() => {
  if (!stats.value) {
    return "";
  }
  const countPart = isSearching.value
    ? `匹配 ${searchResults.value.length} / ${stats.value.total}`
    : `共 ${stats.value.total} 个应用`;
  if (stats.value.skipped > 0) {
    return `${countPart}（跳过 ${stats.value.skipped}）`;
  }
  return countPart;
});

function focusAndSelectSearch() {
  if (activeFolder.value !== null || settingsOpen.value) {
    return;
  }
  void nextTick(() => {
    const input = searchInputRef.value;
    if (!input) {
      return;
    }
    input.focus();
    input.select();
  });
}

function clearSearch() {
  searchQuery.value = "";
  focusAndSelectSearch();
}

function openSettingsOverlay() {
  if (isDragging.value) {
    return;
  }
  closeFolderOverlay();
  settingsOpen.value = true;
}

function closeSettingsOverlay() {
  settingsOpen.value = false;
  isRecordingHotkey.value = false;
}

function handleRecordingChange(recording: boolean) {
  isRecordingHotkey.value = recording;
}

async function handleUpdateSettings(partial: PartialSettings) {
  if (settingsSaving.value) {
    return;
  }
  const checked = validatePartialSettings(partial);
  if (!checked.ok) {
    if (partial.hotkey !== undefined) {
      settingsOverlayRef.value?.notifyHotkeySaveError(checked.error);
    }
    showToast({ kind: "error", message: checked.error });
    return;
  }

  const previousSettings: SettingsData = { ...settings.value };
  const previousStatus: AppStatus | null = appStatus.value
    ? {
        ...appStatus.value,
        settings: { ...appStatus.value.settings },
        settings_warnings: [...appStatus.value.settings_warnings],
      }
    : null;

  settingsSaving.value = true;
  try {
    const updated = await updateSettings(checked.value);
    appStatus.value = updated;
    settings.value = updated.settings;
    autostartEnabled.value = updated.autostart_enabled;

    if (checked.value.hotkey !== undefined) {
      settingsOverlayRef.value?.notifyHotkeySaved();
      showToast({
        kind: "success",
        message: `快捷键已更新为 ${formatHotkeyDisplay(updated.settings.hotkey)}`,
      });
    } else if (updated.settings_warnings.length > 0) {
      showToast({
        kind: "error",
        message: updated.settings_warnings[0],
      });
    }
  } catch (err) {
    // 后端拒绝或快捷键冲突时完整回滚前端状态
    settings.value = previousSettings;
    if (previousStatus) {
      appStatus.value = previousStatus;
    }
    const detail = formatErrorMessage(err);
    if (checked.value.hotkey !== undefined) {
      settingsOverlayRef.value?.notifyHotkeySaveError(detail);
    }
    showToast({
      kind: "error",
      message: `保存设置失败：${detail}`,
    });
  } finally {
    settingsSaving.value = false;
  }
}

function openFolder(folderId: string) {
  if (gridDrag.consumeSuppressedClick()) {
    return;
  }
  autoFocusFolderName.value = false;
  openFolderId.value = folderId;
}

function closeFolderOverlay() {
  openFolderId.value = null;
  autoFocusFolderName.value = false;
}

async function handleFolderRename(newName: string) {
  const folder = activeFolder.value;
  if (!folder) {
    return;
  }
  const previousLayout = cloneLayout(layout.value);
  const renamed = renameFolder(previousLayout, folder.id, newName);
  if (!renamed.ok) {
    showToast({ kind: "error", message: renamed.error });
    return;
  }
  await persistLayoutChange(renamed.items, previousLayout, "重命名文件夹失败");
}

async function handleFolderReorder(nextChildren: string[]) {
  const folder = activeFolder.value;
  if (!folder) {
    return;
  }
  const previousLayout = cloneLayout(layout.value);
  const nextLayout = previousLayout.map((item) =>
    item.type === "folder" && item.id === folder.id
      ? { ...item, children: [...nextChildren] }
      : item,
  );
  await persistLayoutChange(nextLayout, previousLayout, "保存文件夹内排序失败");
}

function measureActivePageSlots(): TileSlotRect[] {
  const stage = pagesStageRef.value;
  if (!stage) {
    return [];
  }
  const pageEl = stage.querySelector<HTMLElement>(
    `[data-page-index="${browsePage.value}"]`,
  );
  if (!pageEl) {
    return [];
  }
  const tiles = pageEl.querySelectorAll<HTMLElement>(".grid-tile");
  const slots: TileSlotRect[] = [];
  tiles.forEach((el, idx) => {
    const rect = el.getBoundingClientRect();
    slots.push({
      id: el.dataset.tileId ?? String(idx),
      index: idx,
      left: rect.left,
      top: rect.top,
      width: rect.width,
      height: rect.height,
    });
  });
  return slots;
}

async function handleFolderDragOut(
  appId: string,
  clientX: number,
  clientY: number,
) {
  const folder = activeFolder.value;
  if (!folder) {
    return;
  }
  const previousLayout = cloneLayout(layout.value);
  const slots = measureActivePageSlots();
  const localInsertIndex = resolveDropInsertIndex(
    { x: clientX, y: clientY },
    slots,
  );
  const globalInsertIndex =
    browsePage.value * pageSize.value + localInsertIndex;
  const removed = removeAppFromFolder(
    previousLayout,
    folder.id,
    appId,
    globalInsertIndex,
  );
  if (!removed) {
    return;
  }

  const saved = await persistLayoutChange(
    removed.items,
    previousLayout,
    "移出文件夹失败",
  );
  if (!saved) {
    return;
  }

  const appName = appMap.value.get(appId)?.name ?? "应用";
  if (removed.dissolved) {
    closeFolderOverlay();
    showToast({
      kind: "success",
      message: `已移出「${appName}」，文件夹已自动解散`,
    });
  } else {
    showToast({
      kind: "success",
      message: `已将「${appName}」移出到顶层`,
    });
  }
}

async function handleLaunch(app: AppItem) {
  if (gridDrag.consumeSuppressedClick()) {
    return;
  }
  const feedback = await launchAppWithFeedback(app, launchApp);
  showToast(feedback);
  if (feedback.kind === "success" && settings.value.hide_on_launch) {
    requestAnimatedHide();
  }
}

async function handleLaunchFromFolder(app: AppItem) {
  closeFolderOverlay();
  const feedback = await launchAppWithFeedback(app, launchApp);
  showToast(feedback);
  if (feedback.kind === "success" && settings.value.hide_on_launch) {
    requestAnimatedHide();
  }
}

function isInteractiveElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) {
    return true;
  }
  return (
    target.closest(
      ".grid-tile, .top-bar, .pagination-bar, .warning-bar, .search-drag-hint, .toast, .folder-backdrop, .settings-backdrop, .state-panel button",
    ) !== null
  );
}

function handleRootPointerDown(event: PointerEvent) {
  blankPointerDown =
    event.button === 0 &&
    !settingsOpen.value &&
    activeFolder.value === null &&
    !isDragging.value &&
    !isInteractiveElement(event.target);
}

function handleRootClick(event: MouseEvent) {
  const shouldHide =
    blankPointerDown &&
    !settingsOpen.value &&
    activeFolder.value === null &&
    !isInteractiveElement(event.target);
  blankPointerDown = false;
  if (!shouldHide) {
    return;
  }
  if (gridDrag.consumeSuppressedClick()) {
    return;
  }
  requestAnimatedHide();
}

function handleWheel(event: WheelEvent) {
  if (
    settingsOpen.value ||
    activeFolder.value !== null ||
    isDragging.value ||
    activePageCount.value <= 1
  ) {
    return;
  }
  const step = resolveWheelPageStep(event.deltaX, event.deltaY);
  if (step !== 0) {
    event.preventDefault();
    goToPage(activePage.value + step);
  }
}

function handleGlobalKeyDown(event: KeyboardEvent) {
  if (event.isComposing || isRecordingHotkey.value) {
    return;
  }

  if (event.key === "Escape") {
    event.preventDefault();

    if (isDragging.value) {
      event.stopPropagation();
      gridDrag.cancelDrag();
      return;
    }

    if (settingsOpen.value && settingsOverlayRef.value) {
      event.stopPropagation();
      settingsOverlayRef.value.handleEscape();
      return;
    }

    if (activeFolder.value !== null && folderOverlayRef.value) {
      event.stopPropagation();
      folderOverlayRef.value.handleEscape();
      return;
    }

    const action = resolveEscapeAction(searchQuery.value);
    if (action === "clear") {
      clearSearch();
    } else {
      requestAnimatedHide();
    }
    return;
  }

  if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
    if (
      settingsOpen.value ||
      isDragging.value ||
      activeFolder.value !== null ||
      activePageCount.value <= 1
    ) {
      return;
    }
    // 搜索框有文字且聚焦时保留方向键移动光标，其余情况（含空搜索框聚焦）用于翻页
    if (
      document.activeElement === searchInputRef.value &&
      searchQuery.value.length > 0
    ) {
      return;
    }
    event.preventDefault();
    goToPage(activePage.value + (event.key === "ArrowRight" ? 1 : -1));
  }
}

async function loadInitialStatus() {
  try {
    const status = await getAppStatus();
    appStatus.value = status;
    settings.value = status.settings;
    autostartEnabled.value = status.autostart_enabled;
  } catch (err) {
    showToast({
      kind: "error",
      message: `读取应用状态失败：${formatErrorMessage(err)}`,
    });
  }
}

function applyResponse(res: {
  apps: AppItem[];
  layout: LayoutItem[];
  stats: ScanStats;
}) {
  apps.value = res.apps;
  layout.value = res.layout;
  stats.value = res.stats;
  if (openFolderId.value && !findFolderById(res.layout, openFolderId.value)) {
    closeFolderOverlay();
  }
}

async function loadInitialApps() {
  loading.value = true;
  loadError.value = null;
  try {
    const res = await listApps();
    applyResponse(res);
  } catch (err) {
    loadError.value = formatErrorMessage(err);
  } finally {
    loading.value = false;
  }
}

async function handleRescan() {
  if (isBusy.value || isDragging.value) {
    return;
  }
  rescanning.value = true;
  loadError.value = null;
  try {
    const res = await rescanApps();
    applyResponse(res);
    showToast({
      kind: "success",
      message: `扫描完成：共 ${res.stats.total} 个应用`,
    });
  } catch (err) {
    const detail = formatErrorMessage(err);
    if (apps.value.length === 0) {
      loadError.value = detail;
    } else {
      showToast({ kind: "error", message: `重新扫描失败：${detail}` });
    }
  } finally {
    rescanning.value = false;
  }
}

async function handleAutostartToggle(desired: boolean) {
  if (autostartBusy.value) {
    return;
  }
  const previous = autostartEnabled.value;
  autostartBusy.value = true;
  try {
    const result = await toggleAutostartWithRollback(
      previous,
      desired,
      setAutostart,
    );
    autostartEnabled.value = result.enabled;
    if (appStatus.value) {
      appStatus.value = {
        ...appStatus.value,
        autostart_enabled: result.enabled,
      };
    }
    showToast(result.toast);
  } finally {
    autostartBusy.value = false;
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleGlobalKeyDown, true);
  window.addEventListener("resize", measureStageBounds);
  window.addEventListener("focus", focusAndSelectSearch);

  if (typeof ResizeObserver !== "undefined" && pagesStageRef.value) {
    stageResizeObserver = new ResizeObserver(() => {
      measureStageBounds();
    });
    stageResizeObserver.observe(pagesStageRef.value);
  }
  measureStageBounds();

  void listenWindowShown(() => {
    measureStageBounds();
    playShowAnimation();
    focusAndSelectSearch();
  }).catch(() => {});

  void listenHideRequested(() => {
    requestAnimatedHide();
  }).catch(() => {});

  void listenHotkeyToggle(() => {
    if (settingsOpen.value && isRecordingHotkey.value) {
      // 录制快捷键期间屏蔽全局快捷键触发隐藏
      settingsOverlayRef.value?.notifyCurrentHotkeyPressed();
      return;
    }
    requestAnimatedHide();
  }).catch(() => {});

  void listenAutostartChanged((enabled) => {
    autostartEnabled.value = enabled;
    if (appStatus.value) {
      appStatus.value = {
        ...appStatus.value,
        autostart_enabled: enabled,
      };
    }
  }).catch(() => {});

  void loadInitialStatus();
  void loadInitialApps();
  playShowAnimation();
  focusAndSelectSearch();
});

onBeforeUnmount(() => {
  cancelPendingHide();
  gridDrag.resetDragState();
  stageResizeObserver?.disconnect();
  window.removeEventListener("keydown", handleGlobalKeyDown, true);
  window.removeEventListener("resize", measureStageBounds);
  window.removeEventListener("focus", focusAndSelectSearch);
  if (toastTimer !== undefined) {
    window.clearTimeout(toastTimer);
  }
  if (pageAnimTimer !== undefined) {
    window.clearTimeout(pageAnimTimer);
  }
});
</script>

<template>
  <div
    class="gejian-root"
    :class="[
      backgroundEffectClass,
      stageVisible ? 'stage-visible' : 'stage-hidden',
      { 'drag-active': isDragging },
    ]"
    @pointerdown="handleRootPointerDown"
    @click="handleRootClick"
    @wheel="handleWheel"
  >
    <header class="top-bar">
      <div class="brand-badge" aria-label="格间 Gejian">
        <span class="brand-mark" aria-hidden="true">
          <i class="bm bm-1" />
          <i class="bm bm-2" />
          <i class="bm bm-3" />
          <i class="bm bm-4" />
        </span>
        <span class="brand-title">格间 Gejian</span>
      </div>

      <div class="search-wrap">
        <div class="search-box">
          <svg
            class="search-icon"
            viewBox="0 0 20 20"
            width="16"
            height="16"
            fill="none"
            aria-hidden="true"
          >
            <circle
              cx="9"
              cy="9"
              r="6"
              stroke="currentColor"
              stroke-width="1.8"
            />
            <path
              d="M13.6 13.6L17.2 17.2"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
            />
          </svg>
          <input
            ref="searchInputRef"
            :value="searchQuery"
            type="search"
            class="search-input"
            placeholder="搜索应用名称 / 拼音 / 首字母…"
            aria-label="搜索应用名称或拼音"
            @input="searchQuery = ($event.target as HTMLInputElement).value"
          />
          <button
            v-if="searchQuery"
            type="button"
            class="clear-btn"
            aria-label="清空搜索"
            @click="clearSearch"
          >
            ×
          </button>
        </div>
      </div>

      <div class="utility-strip">
        <span v-if="summaryText" class="summary-pill">{{ summaryText }}</span>

        <button
          type="button"
          class="rescan-btn"
          :disabled="isBusy || isDragging"
          @click="handleRescan"
        >
          {{ rescanning ? "扫描中…" : "重新扫描" }}
        </button>

        <button
          type="button"
          class="settings-btn"
          :class="{ 'has-alert': hasSettingsAlert }"
          :disabled="isDragging"
          aria-label="打开设置"
          title="打开设置"
          @click="openSettingsOverlay"
        >
          <span aria-hidden="true">⚙</span>
          <span>设置</span>
          <span v-if="hasSettingsAlert" class="alert-dot" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div v-if="hotkeyWarning" class="notice-row">
      <div class="warning-bar" role="alert">
        {{ hotkeyWarning }}
      </div>
    </div>

    <div
      v-else-if="settingsWarnings.length > 0 && !settingsOpen"
      class="notice-row"
    >
      <div class="warning-bar" role="alert">
        {{ settingsWarnings[0] }}
      </div>
    </div>

    <div v-if="isSearching && apps.length > 0" class="notice-row">
      <div class="search-drag-hint" role="note">
        搜索筛选中（包含文件夹内应用），已暂停拖拽（按 Esc 清空搜索回到原页面）
      </div>
    </div>

    <main ref="pagesStageRef" class="pages-stage">
      <section v-if="loading && apps.length === 0" class="state-panel">
        <p class="state-title">正在扫描快捷方式…</p>
        <p class="state-desc">正在读取桌面与开始菜单中的应用条目</p>
      </section>

      <section
        v-else-if="loadError && apps.length === 0"
        class="state-panel error"
      >
        <p class="state-title">扫描失败</p>
        <p class="state-desc">{{ loadError }}</p>
        <button type="button" class="action-btn" @click="loadInitialApps">
          重试
        </button>
      </section>

      <section v-else-if="apps.length === 0" class="state-panel">
        <p class="state-title">未发现可启动的应用</p>
        <p class="state-desc">桌面与开始菜单中暂无可用的快捷方式</p>
        <button type="button" class="action-btn" @click="handleRescan">
          重新扫描
        </button>
      </section>

      <section
        v-else-if="isSearching && searchResults.length === 0"
        class="state-panel"
      >
        <p class="state-title">未找到匹配的应用</p>
        <p class="state-desc">没有名称或拼音包含「{{ searchQuery }}」的条目</p>
        <button type="button" class="action-btn" @click="clearSearch">
          清空搜索
        </button>
      </section>

      <div v-else class="pages-viewport">
        <div
          class="pages-track"
          :style="{
            transform: `translate3d(${-activePage * 100}%, 0, 0)`,
          }"
        >
          <template v-if="isSearching">
            <section
              v-for="(pageEntries, pIdx) in searchPages"
              :key="`search-page-${pIdx}`"
              class="page-slide"
              :data-page-index="pIdx"
              :aria-label="`搜索结果第 ${pIdx + 1} 页`"
            >
              <div class="page-grid" :style="pageGridStyle">
                <AppTile
                  v-for="entry in pageEntries"
                  :key="entry.app.id"
                  :app="entry.app"
                  :icon-px="gridMetrics.iconPx"
                  :can-drag="false"
                  :folder-badge="entry.folderName"
                  @select="handleLaunch"
                />
              </div>
            </section>
          </template>

          <template v-else>
            <section
              v-for="(pageItems, pIdx) in browsePages"
              :key="`browse-page-${pIdx}`"
              class="page-slide"
              :data-page-index="pIdx"
              :aria-label="`第 ${pIdx + 1} 页`"
            >
              <TransitionGroup
                name="grid-move"
                tag="div"
                class="page-grid"
                :style="pageGridStyle"
              >
                <template v-for="item in pageItems">
                  <AppTile
                    v-if="item.type === 'app' && appMap.get(item.id)"
                    :key="item.id"
                    :app="appMap.get(item.id)!"
                    :icon-px="gridMetrics.iconPx"
                    :can-drag="canDrag"
                    :is-placeholder="gridDrag.draggingId.value === item.id"
                    :is-merge-target="gridDrag.mergeTargetId.value === item.id"
                    @tile-pointerdown="
                      gridDrag.handleTilePointerDown(item, $event)
                    "
                    @select="handleLaunch"
                  />
                  <FolderTile
                    v-else-if="item.type === 'folder'"
                    :key="item.id"
                    :folder="item"
                    :preview-apps="getFolderPreviewApps(item)"
                    :icon-px="gridMetrics.iconPx"
                    :can-drag="canDrag"
                    :is-placeholder="gridDrag.draggingId.value === item.id"
                    :is-merge-target="gridDrag.mergeTargetId.value === item.id"
                    @tile-pointerdown="
                      gridDrag.handleTilePointerDown(item, $event)
                    "
                    @open="openFolder"
                  />
                </template>
              </TransitionGroup>
            </section>
          </template>
        </div>

        <div
          v-if="isDragging && browsePage > 0"
          class="edge-flip-zone left"
          :class="{ active: gridDrag.edgeFlipZone.value === 'prev' }"
          aria-hidden="true"
        >
          <span class="edge-flip-label">◀ 上一页</span>
          <span class="edge-flip-bar" />
        </div>

        <div
          v-if="isDragging && browsePage < browsePageCount - 1"
          class="edge-flip-zone right"
          :class="{ active: gridDrag.edgeFlipZone.value === 'next' }"
          aria-hidden="true"
        >
          <span class="edge-flip-label">下一页 ▶</span>
          <span class="edge-flip-bar" />
        </div>
      </div>
    </main>

    <footer
      v-if="apps.length > 0 && (!isSearching || searchResults.length > 0)"
      class="pagination-bar"
      aria-label="分页导航"
    >
      <div class="pagination-dots" role="tablist">
        <button
          v-for="idx in activePageCount"
          :key="idx"
          type="button"
          class="page-dot"
          :class="{ active: activePage === idx - 1 }"
          role="tab"
          :aria-selected="activePage === idx - 1"
          :aria-label="`切换到第 ${idx} 页`"
          :title="`第 ${idx} / ${activePageCount} 页`"
          @click="goToPage(idx - 1)"
        />
      </div>
    </footer>

    <div
      v-if="isDragging && (draggedGhostApp || draggedGhostFolder)"
      class="drag-ghost"
      :style="{
        width: `${gridDrag.dragGhostWidth.value}px`,
        height: `${gridDrag.dragGhostHeight.value}px`,
        transform: `translate3d(${gridDrag.dragGhostX.value}px, ${gridDrag.dragGhostY.value}px, 0)`,
      }"
      aria-hidden="true"
    >
      <template v-if="draggedGhostApp">
        <img
          class="ghost-icon"
          :src="draggedGhostApp.icon"
          :alt="draggedGhostApp.name"
          :width="gridMetrics.iconPx"
          :height="gridMetrics.iconPx"
          :style="{
            width: `${gridMetrics.iconPx}px`,
            height: `${gridMetrics.iconPx}px`,
          }"
          draggable="false"
        />
        <span class="ghost-name">{{ draggedGhostApp.name }}</span>
      </template>
      <template v-else-if="draggedGhostFolder">
        <div
          class="ghost-folder-preview"
          :style="{
            width: `${gridMetrics.iconPx}px`,
            height: `${gridMetrics.iconPx}px`,
          }"
        >
          <div
            v-for="slotIndex in 4"
            :key="slotIndex"
            class="ghost-preview-cell"
          >
            <img
              v-if="getFolderPreviewApps(draggedGhostFolder)[slotIndex - 1]"
              class="ghost-mini-icon"
              :src="getFolderPreviewApps(draggedGhostFolder)[slotIndex - 1].icon"
              :alt="getFolderPreviewApps(draggedGhostFolder)[slotIndex - 1].name"
              :width="ghostMiniIconPx"
              :height="ghostMiniIconPx"
              :style="{
                width: `${ghostMiniIconPx}px`,
                height: `${ghostMiniIconPx}px`,
              }"
              draggable="false"
            />
          </div>
        </div>
        <span class="ghost-name">{{ draggedGhostFolder.name }}</span>
      </template>
    </div>

    <Transition name="folder-zoom">
      <FolderOverlay
        v-if="activeFolder"
        ref="folderOverlayRef"
        :folder="activeFolder"
        :app-map="appMap"
        :auto-focus-name="autoFocusFolderName"
        @close="closeFolderOverlay"
        @launch="handleLaunchFromFolder"
        @rename="handleFolderRename"
        @reorder="handleFolderReorder"
        @drag-out="handleFolderDragOut"
      />
    </Transition>

    <Transition name="settings-zoom">
      <SettingsOverlay
        v-if="settingsOpen"
        ref="settingsOverlayRef"
        :settings="settings"
        :hotkey-registered="appStatus?.hotkey_registered ?? false"
        :actual-background-effect="
          appStatus?.background_effect ?? settings.background_effect
        "
        :autostart-enabled="autostartEnabled"
        :autostart-busy="autostartBusy"
        :saving="settingsSaving"
        :settings-warnings="settingsWarnings"
        @close="closeSettingsOverlay"
        @update-settings="handleUpdateSettings"
        @toggle-autostart="handleAutostartToggle"
        @recording-change="handleRecordingChange"
      />
    </Transition>

    <div
      v-if="toast"
      class="toast"
      :class="toast.kind"
      role="status"
      aria-live="polite"
    >
      {{ toast.message }}
    </div>
  </div>
</template>

<style>
html,
body,
#app {
  margin: 0;
  padding: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background-color: transparent;
}
</style>

<style scoped>
.gejian-root {
  width: 100vw;
  height: 100vh;
  display: flex;
  flex-direction: column;
  color: #f4f7fb;
  font-family: "Segoe UI", "Microsoft YaHei UI", sans-serif;
  box-sizing: border-box;
  overflow: hidden;
  will-change: opacity, transform;
  transition:
    opacity 190ms cubic-bezier(0.2, 0.85, 0.25, 1),
    transform 190ms cubic-bezier(0.2, 0.85, 0.25, 1);
}

/* 原生亚克力/云母成功时叠加轻微暗色纱层，保证浅色壁纸下文字依然高对比清晰 */
.gejian-root.effect-acrylic {
  background: radial-gradient(
    circle at 50% 18%,
    rgba(24, 34, 52, 0.42) 0%,
    rgba(10, 14, 22, 0.56) 100%
  );
}

.gejian-root.effect-mica {
  background: radial-gradient(
    circle at 50% 18%,
    rgba(20, 28, 44, 0.36) 0%,
    rgba(10, 14, 22, 0.52) 100%
  );
}

/* 回退模式：无系统毛玻璃时渲染高雅半透明深色背景，绝不白屏或全透明 */
.gejian-root.effect-fallback {
  background: radial-gradient(
    circle at 50% 16%,
    rgba(26, 36, 54, 0.92) 0%,
    rgba(12, 16, 26, 0.95) 100%
  );
}

.gejian-root.stage-visible {
  opacity: 1;
  transform: scale(1);
}

.gejian-root.stage-hidden {
  opacity: 0;
  transform: scale(1.03);
}

.gejian-root.drag-active {
  user-select: none;
  cursor: grabbing;
}

.brand-badge {
  position: absolute;
  left: 1.75rem;
  top: 50%;
  transform: translateY(-35%);
  display: inline-flex;
  align-items: center;
  gap: 0.52rem;
  user-select: none;
  pointer-events: none;
}

.brand-mark {
  width: 22px;
  height: 22px;
  padding: 3px;
  box-sizing: border-box;
  border-radius: 6px;
  background-color: rgba(18, 25, 39, 0.85);
  border: 1px solid rgba(255, 255, 255, 0.18);
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  grid-template-rows: repeat(2, 1fr);
  gap: 2px;
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.35);
}

.bm {
  display: block;
  border-radius: 2px;
}

.bm-1 {
  background-color: #60a5fa;
}

.bm-2 {
  background-color: #34d399;
}

.bm-3 {
  background-color: #fbbf24;
}

.bm-4 {
  background-color: #c084fc;
}

.brand-title {
  font-size: 0.9rem;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: rgba(244, 247, 251, 0.9);
  text-shadow: 0 1px 4px rgba(0, 0, 0, 0.8);
}

.top-bar {
  position: relative;
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 76px;
  padding: 1.2rem 1.75rem 0.5rem;
  box-sizing: border-box;
}

.search-wrap {
  width: min(440px, 46vw);
  min-width: 240px;
}

.search-box {
  position: relative;
  display: flex;
  align-items: center;
}

.search-icon {
  position: absolute;
  left: 0.95rem;
  color: rgba(235, 243, 255, 0.72);
  pointer-events: none;
}

.search-input {
  width: 100%;
  box-sizing: border-box;
  padding: 0.62rem 2.2rem 0.62rem 2.55rem;
  border-radius: 14px;
  border: 1px solid rgba(255, 255, 255, 0.22);
  background-color: rgba(255, 255, 255, 0.11);
  backdrop-filter: blur(18px);
  color: #f6f9fc;
  font-size: 0.94rem;
  outline: none;
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.16),
    0 6px 22px rgba(0, 0, 0, 0.24);
  transition:
    background-color 0.16s ease,
    border-color 0.16s ease,
    box-shadow 0.16s ease;
}

.search-input::placeholder {
  color: rgba(226, 236, 248, 0.68);
}

.search-input:focus {
  background-color: rgba(20, 28, 42, 0.45);
  border-color: rgba(121, 184, 255, 0.85);
  box-shadow:
    0 0 0 3px rgba(121, 184, 255, 0.22),
    0 8px 26px rgba(0, 0, 0, 0.3);
}

.search-input::-webkit-search-cancel-button {
  -webkit-appearance: none;
  appearance: none;
}

.clear-btn {
  position: absolute;
  right: 0.5rem;
  width: 1.55rem;
  height: 1.55rem;
  border: none;
  border-radius: 50%;
  background-color: rgba(255, 255, 255, 0.12);
  color: #e6edf3;
  font-size: 1rem;
  line-height: 1;
  cursor: pointer;
}

.clear-btn:hover {
  background-color: rgba(255, 255, 255, 0.24);
}

.utility-strip {
  position: absolute;
  right: 1.75rem;
  top: 50%;
  transform: translateY(-35%);
  display: flex;
  align-items: center;
  gap: 0.55rem;
}

.summary-pill {
  font-size: 0.78rem;
  color: rgba(235, 243, 255, 0.82);
  text-shadow: 0 1px 3px rgba(0, 0, 0, 0.75);
  white-space: nowrap;
}

.rescan-btn,
.settings-btn,
.action-btn {
  display: inline-flex;
  align-items: center;
  gap: 0.34rem;
  padding: 0.4rem 0.82rem;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.2);
  background-color: rgba(18, 26, 38, 0.48);
  backdrop-filter: blur(14px);
  color: #f4f7fb;
  font-size: 0.82rem;
  cursor: pointer;
  white-space: nowrap;
  position: relative;
}

.rescan-btn:hover:not(:disabled),
.settings-btn:hover:not(:disabled),
.action-btn:hover {
  background-color: rgba(255, 255, 255, 0.18);
  border-color: rgba(255, 255, 255, 0.34);
}

.rescan-btn:disabled,
.settings-btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.alert-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background-color: #f2b84b;
  box-shadow: 0 0 6px rgba(242, 184, 75, 0.85);
}

.notice-row {
  display: flex;
  justify-content: center;
  padding: 0.2rem 1.5rem 0.15rem;
  z-index: 9;
}

.warning-bar {
  padding: 0.36rem 0.95rem;
  border-radius: 999px;
  background-color: rgba(74, 48, 12, 0.78);
  border: 1px solid rgba(242, 184, 75, 0.58);
  backdrop-filter: blur(14px);
  color: #ffe3a8;
  font-size: 0.8rem;
  box-shadow: 0 4px 16px rgba(0, 0, 0, 0.3);
}

.search-drag-hint {
  padding: 0.3rem 0.9rem;
  border-radius: 999px;
  background-color: rgba(18, 34, 58, 0.68);
  border: 1px solid rgba(121, 184, 255, 0.36);
  backdrop-filter: blur(12px);
  color: #bddbff;
  font-size: 0.78rem;
}

.pages-stage {
  position: relative;
  flex: 1;
  min-height: 0;
  width: 100%;
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: center;
}

.state-panel {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.65rem;
  padding: 1.5rem 2.2rem;
  border-radius: 18px;
  background-color: rgba(16, 22, 34, 0.68);
  border: 1px solid rgba(255, 255, 255, 0.14);
  backdrop-filter: blur(18px);
  text-align: center;
  color: #d6e2f0;
}

.state-panel.error .state-title {
  color: #ff8b82;
}

.state-title {
  margin: 0;
  font-size: 1.08rem;
  font-weight: 600;
  color: #f6f9fc;
}

.state-desc {
  margin: 0;
  max-width: 440px;
  font-size: 0.88rem;
  line-height: 1.5;
}

.pages-viewport {
  position: relative;
  width: 100%;
  height: 100%;
  overflow: hidden;
}

.pages-track {
  display: flex;
  width: 100%;
  height: 100%;
  will-change: transform;
  transition: transform 240ms cubic-bezier(0.22, 0.85, 0.28, 1);
}

.page-slide {
  flex: 0 0 100%;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  box-sizing: border-box;
  padding: 12px 0;
}

.page-grid {
  display: grid;
  align-content: start;
  justify-content: center;
}

.grid-move-move {
  transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
}

.edge-flip-zone {
  position: fixed;
  top: 50%;
  transform: translateY(-50%);
  z-index: 35;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.45rem;
  width: 56px;
  height: 148px;
  border-radius: 16px;
  background-color: rgba(18, 28, 44, 0.56);
  border: 1px solid rgba(255, 255, 255, 0.16);
  backdrop-filter: blur(14px);
  color: rgba(235, 243, 255, 0.85);
  pointer-events: none;
  transition:
    background-color 0.16s ease,
    border-color 0.16s ease,
    transform 0.16s ease;
}

.edge-flip-zone.left {
  left: 10px;
}

.edge-flip-zone.right {
  right: 10px;
}

.edge-flip-zone.active {
  background-color: rgba(56, 139, 253, 0.34);
  border-color: #79b8ff;
  color: #ffffff;
  box-shadow: 0 0 24px rgba(88, 166, 255, 0.38);
}

.edge-flip-label {
  writing-mode: vertical-rl;
  font-size: 0.78rem;
  font-weight: 600;
  letter-spacing: 0.08em;
}

.edge-flip-bar {
  width: 34px;
  height: 4px;
  border-radius: 999px;
  background-color: rgba(255, 255, 255, 0.18);
  overflow: hidden;
  position: relative;
}

.edge-flip-zone.active .edge-flip-bar::after {
  content: "";
  position: absolute;
  inset: 0;
  background-color: #79b8ff;
  transform-origin: left center;
  animation: edge-dwell-fill 600ms linear forwards;
}

@keyframes edge-dwell-fill {
  from {
    transform: scaleX(0);
  }
  to {
    transform: scaleX(1);
  }
}

.pagination-bar {
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 54px;
  padding: 0.35rem 1rem 1.05rem;
  box-sizing: border-box;
}

.pagination-dots {
  display: inline-flex;
  align-items: center;
  gap: 0.55rem;
  padding: 0.42rem 0.85rem;
  border-radius: 999px;
  background-color: rgba(15, 22, 34, 0.42);
  border: 1px solid rgba(255, 255, 255, 0.14);
  backdrop-filter: blur(14px);
}

.page-dot {
  width: 9px;
  height: 9px;
  padding: 0;
  border: none;
  border-radius: 999px;
  background-color: rgba(255, 255, 255, 0.38);
  cursor: pointer;
  transition:
    width 0.2s ease,
    background-color 0.2s ease,
    transform 0.15s ease;
}

.page-dot:hover {
  background-color: rgba(255, 255, 255, 0.72);
  transform: scale(1.12);
}

.page-dot.active {
  width: 24px;
  background-color: #ffffff;
  box-shadow: 0 0 8px rgba(255, 255, 255, 0.55);
}

.drag-ghost {
  position: fixed;
  left: 0;
  top: 0;
  z-index: 50;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-start;
  gap: 0.45rem;
  padding: 0.65rem 0.45rem 0.5rem;
  border: 1px solid rgba(121, 184, 255, 0.85);
  border-radius: 16px;
  background-color: rgba(26, 37, 56, 0.84);
  backdrop-filter: blur(12px);
  color: #f6f9fc;
  opacity: 0.9;
  box-shadow: 0 16px 36px rgba(0, 0, 0, 0.52);
  pointer-events: none;
  will-change: transform;
}

.ghost-icon {
  width: 60px;
  height: 60px;
  object-fit: contain;
  pointer-events: none;
}

.ghost-folder-preview {
  width: 60px;
  height: 60px;
  box-sizing: border-box;
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  grid-template-rows: repeat(2, 1fr);
  gap: 4px;
  padding: 6px;
  border-radius: 15px;
  background-color: rgba(255, 255, 255, 0.18);
  border: 1px solid rgba(255, 255, 255, 0.34);
  pointer-events: none;
}

.ghost-preview-cell {
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.ghost-mini-icon {
  width: 22px;
  height: 22px;
  object-fit: contain;
  pointer-events: none;
}

.ghost-name {
  width: 100%;
  font-size: 0.82rem;
  font-weight: 500;
  line-height: 1.28;
  text-align: center;
  text-shadow: 0 1px 3px rgba(0, 0, 0, 0.9);
  word-break: break-word;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  pointer-events: none;
}

/* 文件夹与设置面板缩放与淡入淡出动画 */
.folder-zoom-enter-active,
.folder-zoom-leave-active,
.settings-zoom-enter-active,
.settings-zoom-leave-active {
  transition: opacity 200ms cubic-bezier(0.2, 0.85, 0.25, 1);
}

.folder-zoom-enter-active :deep(.folder-panel),
.folder-zoom-leave-active :deep(.folder-panel),
.settings-zoom-enter-active :deep(.settings-panel),
.settings-zoom-leave-active :deep(.settings-panel) {
  transition:
    transform 200ms cubic-bezier(0.2, 0.85, 0.25, 1),
    opacity 200ms cubic-bezier(0.2, 0.85, 0.25, 1);
}

.folder-zoom-enter-from,
.folder-zoom-leave-to,
.settings-zoom-enter-from,
.settings-zoom-leave-to {
  opacity: 0;
}

.folder-zoom-enter-from :deep(.folder-panel),
.folder-zoom-leave-to :deep(.folder-panel),
.settings-zoom-enter-from :deep(.settings-panel),
.settings-zoom-leave-to :deep(.settings-panel) {
  transform: scale(0.92);
  opacity: 0;
}

.toast {
  position: fixed;
  right: 1.5rem;
  bottom: 1.5rem;
  z-index: 60;
  max-width: 380px;
  padding: 0.65rem 1.05rem;
  border-radius: 12px;
  font-size: 0.86rem;
  line-height: 1.4;
  border: 1px solid transparent;
  backdrop-filter: blur(18px);
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.42);
}

.toast.success {
  background-color: rgba(20, 48, 34, 0.86);
  border-color: rgba(63, 185, 80, 0.62);
  color: #b7f7ce;
}

.toast.error {
  background-color: rgba(62, 22, 26, 0.88);
  border-color: rgba(248, 81, 73, 0.68);
  color: #ffd0cc;
}

@media (max-width: 960px) {
  .top-bar {
    flex-direction: column;
    gap: 0.55rem;
    padding-top: 0.85rem;
  }

  .search-wrap {
    width: min(440px, 90vw);
  }

  .brand-badge,
  .utility-strip {
    position: static;
    transform: none;
  }
}

/* 尊重系统「减少动画」偏好：所有切换与翻页直接瞬时生效 */
@media (prefers-reduced-motion: reduce) {
  .gejian-root,
  .pages-track,
  .grid-move-move,
  .page-dot,
  .search-input,
  .edge-flip-zone,
  .folder-zoom-enter-active,
  .folder-zoom-leave-active,
  .folder-zoom-enter-active :deep(.folder-panel),
  .folder-zoom-leave-active :deep(.folder-panel),
  .settings-zoom-enter-active,
  .settings-zoom-leave-active,
  .settings-zoom-enter-active :deep(.settings-panel),
  .settings-zoom-leave-active :deep(.settings-panel) {
    transition: none !important;
  }

  .gejian-root.stage-hidden {
    transform: none;
  }

  .folder-zoom-enter-from :deep(.folder-panel),
  .folder-zoom-leave-to :deep(.folder-panel),
  .settings-zoom-enter-from :deep(.settings-panel),
  .settings-zoom-leave-to :deep(.settings-panel) {
    transform: none;
  }

  .edge-flip-zone.active .edge-flip-bar::after {
    animation: none;
  }
}
</style>
