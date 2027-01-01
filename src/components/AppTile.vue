<script setup lang="ts">
import type { AppItem } from "../ipc";

const props = withDefaults(
  defineProps<{
    app: AppItem;
    iconPx?: number;
    canDrag?: boolean;
    isPlaceholder?: boolean;
    isMergeTarget?: boolean;
    folderBadge?: string | null;
  }>(),
  {
    iconPx: 60,
    canDrag: false,
    isPlaceholder: false,
    isMergeTarget: false,
    folderBadge: null,
  },
);

const emit = defineEmits<{
  (e: "tile-pointerdown", event: PointerEvent): void;
  (e: "select", app: AppItem): void;
}>();

function handlePointerDown(event: PointerEvent) {
  emit("tile-pointerdown", event);
}

function handleClick() {
  emit("select", props.app);
}
</script>

<template>
  <button
    type="button"
    class="grid-tile app-tile"
    :class="{
      'can-drag': canDrag,
      'is-placeholder': isPlaceholder,
      'is-merge-target': isMergeTarget,
    }"
    :data-tile-id="app.id"
    data-tile-kind="app"
    :title="folderBadge ? `${app.name}（${folderBadge}）` : app.name"
    @pointerdown="handlePointerDown"
    @click="handleClick"
  >
    <span v-if="canDrag" class="drag-handle" aria-hidden="true">⋮⋮</span>
    <span v-if="isMergeTarget" class="merge-badge" aria-hidden="true">合并</span>
    <img
      class="app-icon"
      :src="app.icon"
      :alt="app.name"
      :width="iconPx"
      :height="iconPx"
      :style="{ width: `${iconPx}px`, height: `${iconPx}px` }"
      draggable="false"
    />
    <span class="app-name">{{ app.name }}</span>
    <span v-if="folderBadge" class="folder-badge">{{ folderBadge }}</span>
  </button>
</template>

<style scoped>
.app-tile {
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

.app-tile.can-drag {
  cursor: grab;
}

.app-tile:hover {
  background-color: rgba(255, 255, 255, 0.11);
  border-color: rgba(255, 255, 255, 0.18);
}

.app-tile:focus-visible {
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

.app-tile.can-drag:hover .drag-handle {
  opacity: 0.9;
}

.app-tile.is-placeholder {
  opacity: 0.28;
  border: 1.5px dashed rgba(121, 184, 255, 0.9);
  background-color: rgba(121, 184, 255, 0.12);
}

.app-tile.is-merge-target {
  transform: scale(1.09);
  background-color: rgba(88, 166, 255, 0.24);
  border-color: #79b8ff;
  box-shadow: 0 0 0 3px rgba(121, 184, 255, 0.36);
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

.app-icon {
  width: 60px;
  height: 60px;
  object-fit: contain;
  filter: drop-shadow(0 4px 10px rgba(0, 0, 0, 0.38));
  user-select: none;
  pointer-events: none;
}

.app-name {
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

.folder-badge {
  max-width: 100%;
  padding: 0.08rem 0.44rem;
  border-radius: 999px;
  background-color: rgba(15, 28, 46, 0.72);
  border: 1px solid rgba(147, 197, 253, 0.42);
  color: #bfdbfe;
  font-size: 0.68rem;
  line-height: 1.25;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none;
}

@media (prefers-reduced-motion: reduce) {
  .app-tile,
  .drag-handle {
    transition: none;
  }
}
</style>
