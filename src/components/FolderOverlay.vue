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
  type TileSlotRect,
  hasExceededDragThreshold,
  reorderList,
  resolveDropIntent,
} from "../drag";
import type { AppItem, LayoutFolderItem } from "../ipc";
import { MAX_FOLDER_NAME_CHARS, validateFolderName } from "../layout";
import AppTile from "./AppTile.vue";

const props = withDefaults(
  defineProps<{
    folder: LayoutFolderItem;
    appMap: ReadonlyMap<string, AppItem>;
    autoFocusName?: boolean;
  }>(),
  {
    autoFocusName: false,
  },
);

const emit = defineEmits<{
  (e: "close"): void;
  (e: "launch", app: AppItem): void;
  (e: "rename", newName: string): void;
  (e: "reorder", nextChildren: string[]): void;
  (e: "drag-out", appId: string, clientX: number, clientY: number): void;
}>();

const panelRef = ref<HTMLElement | null>(null);
const gridRef = ref<HTMLElement | null>(null);
const nameInputRef = ref<HTMLInputElement | null>(null);

// 文件夹名称行内编辑状态
const isEditingName = ref(false);
const draftName = ref(props.folder.name);
const nameError = ref<string | null>(null);
let cancelingEdit = false;

// 面板内子应用拖拽与拖出状态
const localChildren = ref<string[]>([...props.folder.children]);
const draggingAppId = ref<string | null>(null);
const isDraggingOutside = ref(false);
const ghostX = ref(0);
const ghostY = ref(0);
const ghostWidth = ref(108);
const ghostHeight = ref(108);

interface PendingChildPointer {
  pointerId: number;
  app: AppItem;
  startX: number;
  startY: number;
  offsetX: number;
  offsetY: number;
  tileWidth: number;
  tileHeight: number;
}

let pendingPointer: PendingChildPointer | null = null;
let childrenBeforeDrag: string[] = [];
let childSlots: Omit<TileSlotRect, "id">[] = [];
let panelRectSnapshot: DOMRect | null = null;
let suppressNextClick = false;
let pointerDownOnBackdrop = false;

const isDragging = computed(() => draggingAppId.value !== null);

const orderedChildApps = computed<AppItem[]>(() => {
  const result: AppItem[] = [];
  for (const id of localChildren.value) {
    const app = props.appMap.get(id);
    if (app) {
      result.push(app);
    }
  }
  return result;
});

const draggedApp = computed<AppItem | null>(() => {
  if (!draggingAppId.value) {
    return null;
  }
  return props.appMap.get(draggingAppId.value) ?? null;
});

watch(
  () => props.folder.children,
  (next) => {
    if (!isDragging.value) {
      localChildren.value = [...next];
    }
  },
  { deep: true },
);

watch(
  () => props.folder.name,
  (next) => {
    if (!isEditingName.value) {
      draftName.value = next;
    }
  },
);

function startEditingName() {
  if (isDragging.value) {
    return;
  }
  cancelingEdit = false;
  draftName.value = props.folder.name;
  nameError.value = null;
  isEditingName.value = true;
  void nextTick(() => {
    const input = nameInputRef.value;
    if (!input) {
      return;
    }
    input.focus();
    input.select();
  });
}

function cancelEditingName() {
  cancelingEdit = true;
  draftName.value = props.folder.name;
  nameError.value = null;
  isEditingName.value = false;
}

function confirmEditingName() {
  if (!isEditingName.value) {
    return;
  }
  const checked = validateFolderName(draftName.value);
  if (!checked.ok) {
    nameError.value = checked.error;
    void nextTick(() => {
      nameInputRef.value?.focus();
    });
    return;
  }
  nameError.value = null;
  isEditingName.value = false;
  if (checked.value !== props.folder.name) {
    emit("rename", checked.value);
  }
}

function handleNameKeyDown(event: KeyboardEvent) {
  if (event.isComposing) {
    return;
  }
  if (event.key === "Enter") {
    event.preventDefault();
    event.stopPropagation();
    confirmEditingName();
  } else if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    cancelEditingName();
  }
}

function handleNameBlur() {
  if (cancelingEdit) {
    cancelingEdit = false;
    return;
  }
  if (!isEditingName.value) {
    return;
  }
  const checked = validateFolderName(draftName.value);
  if (!checked.ok) {
    draftName.value = props.folder.name;
    nameError.value = null;
    isEditingName.value = false;
    return;
  }
  nameError.value = null;
  isEditingName.value = false;
  if (checked.value !== props.folder.name) {
    emit("rename", checked.value);
  }
}

function snapshotOverlayGeometry() {
  panelRectSnapshot = panelRef.value?.getBoundingClientRect() ?? null;
  const container = gridRef.value;
  if (!container) {
    childSlots = [];
    return;
  }
  const tiles = container.querySelectorAll<HTMLElement>(".grid-tile");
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
  childSlots = slots;
}

function isOutsidePanel(clientX: number, clientY: number): boolean {
  const rect = panelRectSnapshot ?? panelRef.value?.getBoundingClientRect();
  if (!rect) {
    return false;
  }
  return (
    clientX < rect.left ||
    clientX > rect.right ||
    clientY < rect.top ||
    clientY > rect.bottom
  );
}

function detachPointerListeners() {
  window.removeEventListener("pointermove", handleWindowPointerMove);
  window.removeEventListener("pointerup", handleWindowPointerUp);
  window.removeEventListener("pointercancel", handleWindowPointerCancel);
}

function resetChildDragState() {
  detachPointerListeners();
  pendingPointer = null;
  draggingAppId.value = null;
  isDraggingOutside.value = false;
  childSlots = [];
  panelRectSnapshot = null;
}

function cancelChildDrag() {
  if (!isDragging.value) {
    resetChildDragState();
    return;
  }
  localChildren.value = [...childrenBeforeDrag];
  childrenBeforeDrag = [];
  resetChildDragState();
  suppressNextClick = true;
  window.requestAnimationFrame(() => {
    suppressNextClick = false;
  });
}

function handleChildPointerDown(app: AppItem, event: PointerEvent) {
  if (event.button !== 0 || !event.isPrimary) {
    return;
  }
  const tileEl = event.currentTarget as HTMLElement | null;
  if (!tileEl) {
    return;
  }
  const rect = tileEl.getBoundingClientRect();
  pendingPointer = {
    pointerId: event.pointerId,
    app,
    startX: event.clientX,
    startY: event.clientY,
    offsetX: event.clientX - rect.left,
    offsetY: event.clientY - rect.top,
    tileWidth: rect.width,
    tileHeight: rect.height,
  };
  window.addEventListener("pointermove", handleWindowPointerMove);
  window.addEventListener("pointerup", handleWindowPointerUp);
  window.addEventListener("pointercancel", handleWindowPointerCancel);
}

function handleWindowPointerMove(event: PointerEvent) {
  if (!pendingPointer || event.pointerId !== pendingPointer.pointerId) {
    return;
  }

  if (!isDragging.value) {
    if (
      !hasExceededDragThreshold(
        { x: pendingPointer.startX, y: pendingPointer.startY },
        { x: event.clientX, y: event.clientY },
      )
    ) {
      return;
    }

    if (isEditingName.value) {
      cancelEditingName();
    }
    snapshotOverlayGeometry();
    childrenBeforeDrag = [...localChildren.value];
    draggingAppId.value = pendingPointer.app.id;
    ghostWidth.value = pendingPointer.tileWidth;
    ghostHeight.value = pendingPointer.tileHeight;
    suppressNextClick = true;
  }

  event.preventDefault();
  ghostX.value = event.clientX - pendingPointer.offsetX;
  ghostY.value = event.clientY - pendingPointer.offsetY;

  const outside = isOutsidePanel(event.clientX, event.clientY);
  if (outside) {
    if (!isDraggingOutside.value) {
      isDraggingOutside.value = true;
      localChildren.value = [...childrenBeforeDrag];
    }
    return;
  }

  isDraggingOutside.value = false;
  const activeId = draggingAppId.value;
  if (!activeId || childSlots.length === 0) {
    return;
  }
  const currentIdx = localChildren.value.indexOf(activeId);
  if (currentIdx < 0) {
    return;
  }

  const slotsWithIds: TileSlotRect[] = childSlots
    .slice(0, localChildren.value.length)
    .map((slot, idx) => ({
      ...slot,
      id: localChildren.value[idx],
      index: idx,
    }));

  const intent = resolveDropIntent(
    { x: event.clientX, y: event.clientY },
    slotsWithIds,
    activeId,
    { allowFolderMerge: false },
  );

  if (
    intent &&
    intent.kind === "reorder" &&
    intent.targetIndex !== currentIdx
  ) {
    localChildren.value = reorderList(
      localChildren.value,
      currentIdx,
      intent.targetIndex,
    );
  }
}

function handleWindowPointerUp(event: PointerEvent) {
  if (!pendingPointer || event.pointerId !== pendingPointer.pointerId) {
    return;
  }
  const wasDragging = isDragging.value;
  const activeAppId = draggingAppId.value;
  const droppedOutside = isDraggingOutside.value;
  const finalChildren = [...localChildren.value];
  const previousChildren = [...childrenBeforeDrag];
  childrenBeforeDrag = [];
  resetChildDragState();

  if (!wasDragging || !activeAppId) {
    return;
  }

  suppressNextClick = true;
  window.requestAnimationFrame(() => {
    suppressNextClick = false;
  });

  if (droppedOutside) {
    emit("drag-out", activeAppId, event.clientX, event.clientY);
    return;
  }

  const changed =
    finalChildren.length === previousChildren.length &&
    finalChildren.some((id, idx) => id !== previousChildren[idx]);
  if (changed) {
    emit("reorder", finalChildren);
  }
}

function handleWindowPointerCancel(event: PointerEvent) {
  if (!pendingPointer || event.pointerId !== pendingPointer.pointerId) {
    return;
  }
  cancelChildDrag();
}

function handleChildSelect(app: AppItem) {
  if (isDragging.value || suppressNextClick) {
    suppressNextClick = false;
    return;
  }
  emit("launch", app);
}

function handleBackdropPointerDown(event: PointerEvent) {
  pointerDownOnBackdrop = event.target === event.currentTarget;
}

function handleBackdropClick(event: MouseEvent) {
  const shouldClose =
    pointerDownOnBackdrop &&
    event.target === event.currentTarget &&
    !isDragging.value &&
    !suppressNextClick;
  pointerDownOnBackdrop = false;
  if (shouldClose) {
    emit("close");
  }
}

/** 供父级全局 Esc 监听器调用：先取消拖拽、再取消改名、最后关闭面板。 */
function handleEscape() {
  if (isDragging.value) {
    cancelChildDrag();
    return;
  }
  if (isEditingName.value) {
    cancelEditingName();
    return;
  }
  emit("close");
}

defineExpose({ handleEscape });

onMounted(() => {
  if (props.autoFocusName) {
    startEditingName();
  }
});

onBeforeUnmount(() => {
  resetChildDragState();
});
</script>

<template>
  <div
    class="folder-backdrop"
    :class="{ 'dragging-out': isDraggingOutside }"
    role="dialog"
    aria-modal="true"
    :aria-label="`文件夹：${folder.name}`"
    @pointerdown="handleBackdropPointerDown"
    @click="handleBackdropClick"
  >
    <div
      ref="panelRef"
      class="folder-panel"
      :class="{ 'drag-out-active': isDraggingOutside }"
    >
      <header class="folder-header">
        <div class="folder-title-wrap">
          <template v-if="isEditingName">
            <input
              ref="nameInputRef"
              :value="draftName"
              type="text"
              class="folder-name-input"
              :maxlength="MAX_FOLDER_NAME_CHARS"
              aria-label="文件夹名称"
              placeholder="输入文件夹名称"
              @input="draftName = ($event.target as HTMLInputElement).value"
              @keydown="handleNameKeyDown"
              @blur="handleNameBlur"
            />
          </template>
          <button
            v-else
            type="button"
            class="folder-title-btn"
            title="点击重命名文件夹"
            @click="startEditingName"
          >
            <span class="folder-title-text">{{ folder.name }}</span>
            <span class="edit-hint" aria-hidden="true">✎</span>
          </button>

          <span class="folder-count">{{ orderedChildApps.length }} 个应用</span>
        </div>

        <button
          type="button"
          class="close-btn"
          aria-label="关闭文件夹"
          @click="emit('close')"
        >
          ×
        </button>
      </header>

      <p v-if="nameError" class="name-error" role="alert">
        {{ nameError }}
      </p>

      <p class="folder-hint">
        {{
          isDraggingOutside
            ? "松手即可将应用移出文件夹到顶层"
            : "拖动图标可在文件夹内排序，拖出面板外松手可移回顶层"
        }}
      </p>

      <div ref="gridRef" class="folder-grid-wrap">
        <TransitionGroup name="folder-move" tag="div" class="folder-grid">
          <AppTile
            v-for="app in orderedChildApps"
            :key="app.id"
            :app="app"
            :can-drag="true"
            :is-placeholder="draggingAppId === app.id"
            @tile-pointerdown="handleChildPointerDown(app, $event)"
            @select="handleChildSelect"
          />
        </TransitionGroup>
      </div>
    </div>

    <div
      v-if="isDragging && draggedApp"
      class="child-drag-ghost"
      :class="{ 'is-outside': isDraggingOutside }"
      :style="{
        width: `${ghostWidth}px`,
        height: `${ghostHeight}px`,
        transform: `translate3d(${ghostX}px, ${ghostY}px, 0)`,
      }"
      aria-hidden="true"
    >
      <span v-if="isDraggingOutside" class="drag-out-pill">移出文件夹</span>
      <img
        class="ghost-icon"
        :src="draggedApp.icon"
        :alt="draggedApp.name"
        width="52"
        height="52"
        draggable="false"
      />
      <span class="ghost-name">{{ draggedApp.name }}</span>
    </div>
  </div>
</template>

<style scoped>
.folder-backdrop {
  position: fixed;
  inset: 0;
  z-index: 40;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.5rem;
  background-color: rgba(6, 10, 18, 0.56);
  backdrop-filter: blur(6px);
  transition: background-color 0.18s ease;
}

.folder-backdrop.dragging-out {
  background-color: rgba(6, 10, 18, 0.24);
  backdrop-filter: none;
  user-select: none;
  cursor: grabbing;
}

.folder-panel {
  width: min(600px, 90vw);
  max-height: 76vh;
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
  padding: 1.25rem 1.4rem 1.35rem;
  border-radius: 22px;
  border: 1px solid rgba(255, 255, 255, 0.2);
  background-color: rgba(20, 27, 40, 0.84);
  backdrop-filter: blur(28px);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.14),
    0 24px 64px rgba(0, 0, 0, 0.56);
  box-sizing: border-box;
  transition:
    border-color 0.15s ease,
    opacity 0.15s ease;
}

.folder-panel.drag-out-active {
  border-color: #58a6ff;
  border-style: dashed;
  opacity: 0.85;
}

.folder-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
}

.folder-title-wrap {
  display: flex;
  align-items: center;
  gap: 0.65rem;
  min-width: 0;
  flex: 1;
}

.folder-title-btn {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  max-width: 100%;
  padding: 0.28rem 0.55rem;
  border-radius: 8px;
  border: 1px solid transparent;
  background-color: transparent;
  color: #e6edf3;
  font-size: 1.1rem;
  font-weight: 600;
  cursor: pointer;
}

.folder-title-btn:hover {
  background-color: #202c3f;
  border-color: #344763;
}

.folder-title-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.edit-hint {
  font-size: 0.85rem;
  color: #8ea1b8;
}

.folder-name-input {
  width: min(260px, 60vw);
  padding: 0.34rem 0.65rem;
  border-radius: 8px;
  border: 1px solid #58a6ff;
  background-color: #0e141f;
  color: #e6edf3;
  font-size: 1.02rem;
  font-weight: 600;
  outline: none;
}

.folder-count {
  font-size: 0.8rem;
  color: #8ea1b8;
  white-space: nowrap;
}

.close-btn {
  width: 2rem;
  height: 2rem;
  border: 1px solid #2c3b52;
  border-radius: 8px;
  background-color: #1c2636;
  color: #b7c6d8;
  font-size: 1.15rem;
  line-height: 1;
  cursor: pointer;
}

.close-btn:hover {
  background-color: #28364c;
  color: #e6edf3;
}

.name-error {
  margin: 0;
  font-size: 0.82rem;
  color: #ff8a82;
}

.folder-hint {
  margin: 0;
  font-size: 0.78rem;
  color: #8ea1b8;
}

.folder-grid-wrap {
  overflow-y: auto;
  padding: 0.2rem 0.1rem;
}

.folder-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
  grid-auto-rows: 120px;
  gap: 0.7rem;
  align-items: start;
}

.folder-move-move {
  transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
}

@media (prefers-reduced-motion: reduce) {
  .folder-backdrop,
  .folder-panel,
  .folder-move-move {
    transition: none;
  }
}

.child-drag-ghost {
  position: fixed;
  left: 0;
  top: 0;
  z-index: 55;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.48rem;
  padding: 0.8rem 0.5rem;
  border: 1px solid #58a6ff;
  border-radius: 12px;
  background-color: #1f2b3d;
  color: #e6edf3;
  opacity: 0.9;
  box-shadow: 0 14px 32px rgba(0, 0, 0, 0.55);
  pointer-events: none;
  will-change: transform;
}

.child-drag-ghost.is-outside {
  border-color: #3fb950;
  box-shadow: 0 16px 36px rgba(63, 185, 80, 0.35);
}

.drag-out-pill {
  position: absolute;
  top: -0.75rem;
  left: 50%;
  transform: translateX(-50%);
  padding: 0.14rem 0.5rem;
  border-radius: 999px;
  background-color: #2ea043;
  color: #f0fff4;
  font-size: 0.7rem;
  font-weight: 600;
  white-space: nowrap;
}

.ghost-icon {
  width: 52px;
  height: 52px;
  object-fit: contain;
  pointer-events: none;
}

.ghost-name {
  width: 100%;
  font-size: 0.82rem;
  line-height: 1.3;
  text-align: center;
  word-break: break-word;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  pointer-events: none;
}
</style>
