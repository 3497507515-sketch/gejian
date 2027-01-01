<script setup lang="ts">
import { computed } from "vue";
import type { AppItem, LayoutFolderItem } from "../ipc";

const props = withDefaults(
  defineProps<{
    folder: LayoutFolderItem;
    previewApps: AppItem[];
    iconPx?: number;
    canDrag?: boolean;
    isPlaceholder?: boolean;
    isMergeTarget?: boolean;
  }>(),
  {
    iconPx: 60,
    canDrag: false,
    isPlaceholder: false,
    isMergeTarget: false,
  },
);

const miniIconPx = computed(() => Math.max(15, Math.round(props.iconPx * 0.36)));

const emit = defineEmits<{
  (e: "tile-pointerdown", event: PointerEvent): void;
  (e: "open", folderId: string): void;
}>();

function handlePointerDown(event: PointerEvent) {
  emit("tile-pointerdown", event);
}

function handleClick() {
  emit("open", props.folder.id);
}
</script>

<template>
  <button
    type="button"
    class="grid-tile folder-tile"
    :class="{
      'can-drag': canDrag,
      'is-placeholder': isPlaceholder,
      'is-merge-target': isMergeTarget,
    }"
    :data-tile-id="folder.id"
    data-tile-kind="folder"
    :title="`${folder.name}（${folder.children.length} 个应用）`"
    @pointerdown="handlePointerDown"
    @click="handleClick"
  >
    <span v-if="canDrag" class="drag-handle" aria-hidden="true">⋮⋮</span>
    <span v-if="isMergeTarget" class="merge-badge" aria-hidden="true">加入</span>

    <div
      class="folder-preview"
      :style="{ width: `${iconPx}px`, height: `${iconPx}px` }"
      aria-hidden="true"
    >
      <div
        v-for="slotIndex in 4"
        :key="slotIndex"
        class="preview-cell"
      >
        <img
          v-if="previewApps[slotIndex - 1]"
          class="mini-icon"
          :src="previewApps[slotIndex - 1].icon"
          :alt="previewApps[slotIndex - 1].name"
          :width="miniIconPx"
          :height="miniIconPx"
          :style="{ width: `${miniIconPx}px`, height: `${miniIconPx}px` }"
          draggable="false"
        />
      </div>
    </div>

    <span class="folder-name">{{ folder.name }}</span>
  </button>
</template>

<style scoped>
.folder-tile {
  position: relative;
  width: 100%;
  height: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-start;
  gap: 0.45rem;
  padding: 0.65rem 0.45rem 0.5rem;
  border: 1px solid transparent;
  border-radius: 16px;
  background-color: transparent;
  color: #f4f7fb;
  cursor: pointer;
  touch-action: none;
  user-select: none;
  transition:
    transform 0.14s ease,
    background-color 0.14s ease,
    border-color 0.14s ease,
    box-shadow 0.14s ease,
    opacity 0.14s ease;
}

.folder-tile.can-drag {
  cursor: grab;
}

.folder-tile:hover {
  background-color: rgba(255, 255, 255, 0.11);
  border-color: rgba(255, 255, 255, 0.18);
}

.folder-tile:focus-visible {
  outline: 2px solid #79b8ff;
  outline-offset: 2px;
}

.drag-handle {
  position: absolute;
  top: 0.3rem;
  right: 0.4rem;
  font-size: 0.72rem;
  letter-spacing: -1px;
  color: rgba(226, 236, 248, 0.7);
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.14s ease;
}

.folder-tile.can-drag:hover .drag-handle {
  opacity: 0.9;
}

.folder-tile.is-placeholder {
  opacity: 0.28;
  border: 1.5px dashed rgba(121, 184, 255, 0.9);
  background-color: rgba(121, 184, 255, 0.12);
}

.folder-tile.is-merge-target {
  transform: scale(1.09);
  background-color: rgba(88, 166, 255, 0.26);
  border-color: #79b8ff;
  box-shadow: 0 0 0 3px rgba(121, 184, 255, 0.38);
  z-index: 2;
}

.merge-badge {
  position: absolute;
  top: 0.25rem;
  left: 0.35rem;
  padding: 0.08rem 0.36rem;
  border-radius: 999px;
  background-color: #79b8ff;
  color: #0b1119;
  font-size: 0.65rem;
  font-weight: 700;
  line-height: 1.25;
  pointer-events: none;
}

.folder-preview {
  width: 60px;
  height: 60px;
  box-sizing: border-box;
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  grid-template-rows: repeat(2, 1fr);
  gap: 4px;
  padding: 6px;
  border-radius: 15px;
  background-color: rgba(255, 255, 255, 0.14);
  border: 1px solid rgba(255, 255, 255, 0.24);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.16),
    0 4px 12px rgba(0, 0, 0, 0.32);
  backdrop-filter: blur(12px);
  pointer-events: none;
}

.preview-cell {
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.mini-icon {
  width: 22px;
  height: 22px;
  object-fit: contain;
  user-select: none;
  pointer-events: none;
}

.folder-name {
  width: 100%;
  font-size: 0.82rem;
  font-weight: 500;
  line-height: 1.28;
  text-align: center;
  color: #f6f9fc;
  text-shadow:
    0 1px 3px rgba(0, 0, 0, 0.92),
    0 0 8px rgba(0, 0, 0, 0.65);
  word-break: break-word;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  pointer-events: none;
}

@media (prefers-reduced-motion: reduce) {
  .folder-tile,
  .drag-handle {
    transition: none;
  }
}
</style>
