<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue";
import type {
  BackgroundEffect,
  IconSize,
  PartialSettings,
  SettingsData,
} from "../ipc";
import {
  ALLOWED_ICON_SIZES,
  formatHotkeyDisplay,
  formatHotkeyFromKeyEvent,
} from "../settings";

const props = defineProps<{
  settings: SettingsData;
  hotkeyRegistered: boolean;
  actualBackgroundEffect: string;
  autostartEnabled: boolean;
  autostartBusy: boolean;
  saving: boolean;
  settingsWarnings: string[];
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "update-settings", partial: PartialSettings): void;
  (e: "toggle-autostart", enabled: boolean): void;
  (e: "recording-change", recording: boolean): void;
}>();

const isRecording = ref(false);
const recordingPreview = ref<string | null>(null);
const hotkeyMessage = ref<{ kind: "error" | "info"; text: string } | null>(
  null,
);
let pointerDownOnBackdrop = false;

const iconSizeOptions: { value: IconSize; label: string; hint: string }[] = [
  { value: ALLOWED_ICON_SIZES[0], label: "64", hint: "紧凑" },
  { value: ALLOWED_ICON_SIZES[1], label: "80", hint: "偏小" },
  { value: ALLOWED_ICON_SIZES[2], label: "96", hint: "标准" },
  { value: ALLOWED_ICON_SIZES[3], label: "112", hint: "大图标" },
];

const backgroundOptions: {
  value: BackgroundEffect;
  label: string;
  desc: string;
}[] = [
  { value: "acrylic", label: "亚克力", desc: "通透毛玻璃" },
  { value: "mica", label: "云母", desc: "Win11 柔和材质" },
  { value: "fallback", label: "深色纯底", desc: "半透明纯色" },
];

const currentHotkeyDisplay = computed(() =>
  formatHotkeyDisplay(props.settings.hotkey),
);

const backgroundMismatchNote = computed(() => {
  if (props.actualBackgroundEffect === props.settings.background_effect) {
    return null;
  }
  const names: Record<string, string> = {
    acrylic: "亚克力",
    mica: "云母",
    fallback: "深色纯底",
  };
  const actualLabel =
    names[props.actualBackgroundEffect] ?? props.actualBackgroundEffect;
  return `当前系统实际生效：${actualLabel}`;
});

function setRecording(next: boolean) {
  if (isRecording.value === next) {
    return;
  }
  isRecording.value = next;
  recordingPreview.value = null;
  emit("recording-change", next);

  if (next) {
    window.addEventListener("keydown", handleRecordKeyDown, true);
    window.addEventListener("keyup", handleRecordKeyUp, true);
  } else {
    window.removeEventListener("keydown", handleRecordKeyDown, true);
    window.removeEventListener("keyup", handleRecordKeyUp, true);
  }
}

function toggleRecording() {
  if (props.saving) {
    return;
  }
  hotkeyMessage.value = null;
  setRecording(!isRecording.value);
}

function handleRecordKeyDown(event: KeyboardEvent) {
  if (!isRecording.value) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();

  if (event.key === "Escape" || event.code === "Escape") {
    hotkeyMessage.value = null;
    setRecording(false);
    return;
  }

  if (event.repeat) {
    return;
  }

  const captured = formatHotkeyFromKeyEvent({
    key: event.key,
    code: event.code,
    ctrlKey: event.ctrlKey,
    altKey: event.altKey,
    shiftKey: event.shiftKey,
    metaKey: event.metaKey,
  });

  if (!captured.ok) {
    if (captured.kind === "modifier-only") {
      const mods = captured.previewModifiers ?? [];
      recordingPreview.value =
        mods.length > 0 ? `${formatHotkeyDisplay(mods.join("+"))} + …` : null;
      hotkeyMessage.value = null;
    } else {
      recordingPreview.value = null;
      hotkeyMessage.value = { kind: "error", text: captured.error };
    }
    return;
  }

  recordingPreview.value = captured.display;
  hotkeyMessage.value = null;

  if (
    captured.hotkey === props.settings.hotkey &&
    props.hotkeyRegistered
  ) {
    setRecording(false);
    hotkeyMessage.value = {
      kind: "info",
      text: "与当前生效快捷键相同，未作修改",
    };
    return;
  }

  setRecording(false);
  emit("update-settings", { hotkey: captured.hotkey });
}

function handleRecordKeyUp(event: KeyboardEvent) {
  if (!isRecording.value) {
    return;
  }
  if (!event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey) {
    recordingPreview.value = null;
  }
}

function selectIconSize(size: IconSize) {
  if (props.saving || size === props.settings.icon_size) {
    return;
  }
  emit("update-settings", { icon_size: size });
}

function selectBackgroundEffect(effect: BackgroundEffect) {
  if (props.saving || effect === props.settings.background_effect) {
    return;
  }
  emit("update-settings", { background_effect: effect });
}

function handleHideOnLaunchChange(event: Event) {
  const input = event.target as HTMLInputElement | null;
  if (!input || props.saving) {
    return;
  }
  emit("update-settings", { hide_on_launch: input.checked });
}

function handleAutostartInputChange(event: Event) {
  const input = event.target as HTMLInputElement | null;
  if (!input || props.autostartBusy) {
    return;
  }
  emit("toggle-autostart", input.checked);
}

function handleBackdropPointerDown(event: PointerEvent) {
  pointerDownOnBackdrop = event.target === event.currentTarget;
}

function handleBackdropClick(event: MouseEvent) {
  const shouldClose =
    pointerDownOnBackdrop && event.target === event.currentTarget;
  pointerDownOnBackdrop = false;
  if (shouldClose) {
    setRecording(false);
    emit("close");
  }
}

function handleCloseButton() {
  setRecording(false);
  emit("close");
}

function handleEscape() {
  if (isRecording.value) {
    hotkeyMessage.value = null;
    setRecording(false);
    return;
  }
  emit("close");
}

function notifyCurrentHotkeyPressed() {
  if (!isRecording.value) {
    return;
  }
  hotkeyMessage.value = {
    kind: "info",
    text: "该组合已是当前快捷键（已屏蔽触发隐藏），请按其他组合或按 Esc 取消",
  };
}

function notifyHotkeySaveError(message: string) {
  setRecording(false);
  hotkeyMessage.value = { kind: "error", text: message };
}

function notifyHotkeySaved() {
  setRecording(false);
  hotkeyMessage.value = null;
}

defineExpose({
  handleEscape,
  notifyCurrentHotkeyPressed,
  notifyHotkeySaveError,
  notifyHotkeySaved,
});

onBeforeUnmount(() => {
  setRecording(false);
});
</script>

<template>
  <div
    class="settings-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label="设置"
    @pointerdown="handleBackdropPointerDown"
    @click="handleBackdropClick"
  >
    <section class="settings-panel">
      <header class="settings-header">
        <div>
          <h2 class="settings-title">格间 Gejian · 设置</h2>
          <p class="settings-subtitle">变更即时生效并安全保存至本地配置</p>
        </div>
        <button
          type="button"
          class="close-btn"
          aria-label="关闭设置"
          @click="handleCloseButton"
        >
          ×
        </button>
      </header>

      <div
        v-if="settingsWarnings.length > 0"
        class="settings-warnings"
        role="alert"
      >
        <p v-for="(warn, idx) in settingsWarnings" :key="idx" class="warn-line">
          {{ warn }}
        </p>
      </div>

      <div class="settings-body">
        <!-- 1. 全局快捷键 -->
        <div class="setting-group">
          <div class="setting-row">
            <div class="setting-meta">
              <span class="setting-label">呼出快捷键</span>
              <span
                class="status-tag"
                :class="hotkeyRegistered ? 'ok' : 'warn'"
              >
                {{ hotkeyRegistered ? "已生效" : "未注册（可能被占用）" }}
              </span>
            </div>

            <button
              type="button"
              class="hotkey-recorder"
              :class="{ recording: isRecording }"
              :disabled="saving"
              data-testid="hotkey-recorder"
              @click="toggleRecording"
            >
              <template v-if="isRecording">
                {{ recordingPreview || "请按下新组合键…（Esc 取消）" }}
              </template>
              <template v-else>
                {{ currentHotkeyDisplay }}
              </template>
            </button>
          </div>
          <p
            v-if="hotkeyMessage"
            class="field-msg"
            :class="hotkeyMessage.kind"
            role="status"
          >
            {{ hotkeyMessage.text }}
          </p>
          <p v-else class="field-hint">
            点击右侧按键框后直接按下新组合（需包含 Ctrl / Alt / Shift + 主键）
          </p>
        </div>

        <!-- 2. 图标大小四档 -->
        <div class="setting-group">
          <div class="setting-meta">
            <span class="setting-label">图标大小</span>
            <span class="field-inline-hint">切换后按新尺寸即时重新分页</span>
          </div>
          <div
            class="option-grid cols-4"
            role="radiogroup"
            aria-label="图标大小"
          >
            <button
              v-for="opt in iconSizeOptions"
              :key="opt.value"
              type="button"
              role="radio"
              class="choice-pill"
              :class="{ active: settings.icon_size === opt.value }"
              :aria-checked="settings.icon_size === opt.value"
              :disabled="saving"
              :data-icon-size="opt.value"
              @click="selectIconSize(opt.value)"
            >
              <span class="choice-main">{{ opt.label }}</span>
              <span class="choice-sub">{{ opt.hint }}</span>
            </button>
          </div>
        </div>

        <!-- 3. 背景效果三选 -->
        <div class="setting-group">
          <div class="setting-meta">
            <span class="setting-label">背景效果</span>
            <span v-if="backgroundMismatchNote" class="status-tag warn">
              {{ backgroundMismatchNote }}
            </span>
          </div>
          <div
            class="option-grid cols-3"
            role="radiogroup"
            aria-label="背景效果"
          >
            <button
              v-for="opt in backgroundOptions"
              :key="opt.value"
              type="button"
              role="radio"
              class="choice-pill"
              :class="{ active: settings.background_effect === opt.value }"
              :aria-checked="settings.background_effect === opt.value"
              :disabled="saving"
              :data-bg-effect="opt.value"
              @click="selectBackgroundEffect(opt.value)"
            >
              <span class="choice-main">{{ opt.label }}</span>
              <span class="choice-sub">{{ opt.desc }}</span>
            </button>
          </div>
        </div>

        <!-- 4. 启动应用后自动隐藏 -->
        <div class="setting-group toggle-group">
          <label class="switch-row" :class="{ disabled: saving }">
            <div class="switch-text">
              <span class="setting-label">启动应用后隐藏启动台</span>
              <span class="field-hint">点击应用成功启动后自动收起到系统托盘</span>
            </div>
            <input
              type="checkbox"
              class="switch-input"
              :checked="settings.hide_on_launch"
              :disabled="saving"
              data-testid="hide-on-launch-toggle"
              @change="handleHideOnLaunchChange"
            />
          </label>
        </div>

        <!-- 5. 开机自启（复用 set_autostart 并与托盘菜单双向同步） -->
        <div class="setting-group toggle-group">
          <label class="switch-row" :class="{ disabled: autostartBusy }">
            <div class="switch-text">
              <span class="setting-label">开机自动启动</span>
              <span class="field-hint">
                随系统登录静默启动到托盘，随时用快捷键呼出
              </span>
            </div>
            <input
              type="checkbox"
              class="switch-input"
              :checked="autostartEnabled"
              :disabled="autostartBusy"
              data-testid="autostart-toggle"
              @change="handleAutostartInputChange"
            />
          </label>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.settings-backdrop {
  position: fixed;
  inset: 0;
  z-index: 45;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.5rem;
  background-color: rgba(6, 10, 18, 0.56);
  backdrop-filter: blur(8px);
}

.settings-panel {
  width: min(540px, 92vw);
  max-height: 86vh;
  display: flex;
  flex-direction: column;
  gap: 0.9rem;
  padding: 1.35rem 1.5rem 1.5rem;
  border-radius: 22px;
  border: 1px solid rgba(255, 255, 255, 0.2);
  background-color: rgba(18, 25, 38, 0.88);
  backdrop-filter: blur(30px);
  box-shadow:
    inset 0 1px 0 rgba(255, 255, 255, 0.14),
    0 26px 68px rgba(0, 0, 0, 0.6);
  color: #f4f7fb;
  box-sizing: border-box;
  overflow-y: auto;
}

.settings-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.75rem;
}

.settings-title {
  margin: 0;
  font-size: 1.12rem;
  font-weight: 600;
}

.settings-subtitle {
  margin: 0.2rem 0 0;
  font-size: 0.78rem;
  color: rgba(214, 226, 240, 0.72);
}

.close-btn {
  width: 2rem;
  height: 2rem;
  border: 1px solid rgba(255, 255, 255, 0.16);
  border-radius: 10px;
  background-color: rgba(255, 255, 255, 0.08);
  color: #d6e2f0;
  font-size: 1.15rem;
  line-height: 1;
  cursor: pointer;
}

.close-btn:hover {
  background-color: rgba(255, 255, 255, 0.18);
  color: #ffffff;
}

.settings-warnings {
  padding: 0.65rem 0.85rem;
  border-radius: 12px;
  background-color: rgba(74, 48, 12, 0.72);
  border: 1px solid rgba(242, 184, 75, 0.52);
  color: #ffe3a8;
  font-size: 0.8rem;
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
}

.warn-line {
  margin: 0;
  line-height: 1.4;
}

.settings-body {
  display: flex;
  flex-direction: column;
  gap: 0.85rem;
}

.setting-group {
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
  padding: 0.8rem 0.95rem;
  border-radius: 14px;
  background-color: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.1);
}

.setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  flex-wrap: wrap;
}

.setting-meta {
  display: flex;
  align-items: center;
  gap: 0.55rem;
  flex-wrap: wrap;
}

.setting-label {
  font-size: 0.9rem;
  font-weight: 600;
  color: #f4f7fb;
}

.field-inline-hint {
  font-size: 0.75rem;
  color: rgba(206, 220, 236, 0.68);
}

.status-tag {
  padding: 0.1rem 0.48rem;
  border-radius: 999px;
  font-size: 0.7rem;
  font-weight: 500;
}

.status-tag.ok {
  background-color: rgba(34, 134, 58, 0.28);
  border: 1px solid rgba(63, 185, 80, 0.5);
  color: #9bf5b7;
}

.status-tag.warn {
  background-color: rgba(154, 103, 0, 0.34);
  border: 1px solid rgba(242, 184, 75, 0.55);
  color: #ffe3a8;
}

.hotkey-recorder {
  min-width: 196px;
  padding: 0.48rem 0.85rem;
  border-radius: 10px;
  border: 1px solid rgba(255, 255, 255, 0.24);
  background-color: rgba(12, 18, 28, 0.72);
  color: #f6f9fc;
  font-family: "Cascadia Mono", "Consolas", "Segoe UI", monospace;
  font-size: 0.84rem;
  font-weight: 600;
  cursor: pointer;
  transition:
    border-color 0.15s ease,
    background-color 0.15s ease,
    box-shadow 0.15s ease;
}

.hotkey-recorder:hover:not(:disabled) {
  border-color: rgba(121, 184, 255, 0.75);
  background-color: rgba(20, 32, 50, 0.85);
}

.hotkey-recorder.recording {
  border-color: #79b8ff;
  background-color: rgba(36, 82, 146, 0.48);
  box-shadow: 0 0 0 3px rgba(121, 184, 255, 0.28);
  font-family: "Segoe UI", "Microsoft YaHei UI", sans-serif;
}

.hotkey-recorder:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.field-hint {
  margin: 0;
  font-size: 0.76rem;
  color: rgba(206, 220, 236, 0.68);
  line-height: 1.4;
}

.field-msg {
  margin: 0;
  font-size: 0.78rem;
  line-height: 1.4;
}

.field-msg.error {
  color: #ff9a92;
}

.field-msg.info {
  color: #9ecaff;
}

.option-grid {
  display: grid;
  gap: 0.5rem;
}

.option-grid.cols-4 {
  grid-template-columns: repeat(4, 1fr);
}

.option-grid.cols-3 {
  grid-template-columns: repeat(3, 1fr);
}

.choice-pill {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.15rem;
  padding: 0.55rem 0.45rem;
  border-radius: 12px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background-color: rgba(14, 20, 32, 0.55);
  color: #dce6f2;
  cursor: pointer;
  transition:
    background-color 0.15s ease,
    border-color 0.15s ease,
    box-shadow 0.15s ease;
}

.choice-pill:hover:not(:disabled) {
  background-color: rgba(255, 255, 255, 0.12);
  border-color: rgba(255, 255, 255, 0.28);
}

.choice-pill.active {
  background-color: rgba(56, 139, 253, 0.26);
  border-color: #79b8ff;
  color: #ffffff;
  box-shadow: 0 0 0 2px rgba(121, 184, 255, 0.24);
}

.choice-pill:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.choice-main {
  font-size: 0.88rem;
  font-weight: 600;
}

.choice-sub {
  font-size: 0.7rem;
  color: rgba(214, 226, 240, 0.74);
}

.choice-pill.active .choice-sub {
  color: #d3e7ff;
}

.toggle-group {
  padding: 0.72rem 0.95rem;
}

.switch-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  cursor: pointer;
  user-select: none;
}

.switch-row.disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.switch-text {
  display: flex;
  flex-direction: column;
  gap: 0.18rem;
}

.switch-input {
  width: 1.15rem;
  height: 1.15rem;
  margin: 0;
  accent-color: #79b8ff;
  cursor: pointer;
  flex-shrink: 0;
}

@media (prefers-reduced-motion: reduce) {
  .hotkey-recorder,
  .choice-pill {
    transition: none;
  }
}
</style>
