import type { BackgroundEffect, IconSize, PartialSettings } from "./ipc";

export const ALLOWED_ICON_SIZES: readonly IconSize[] = [64, 80, 96, 112];
export const ALLOWED_BACKGROUND_EFFECTS: readonly BackgroundEffect[] = [
  "acrylic",
  "mica",
  "fallback",
];

export const DEFAULT_HOTKEY = "ctrl+shift+space";
export const DEFAULT_ICON_SIZE: IconSize = 96;
export const DEFAULT_BACKGROUND_EFFECT: BackgroundEffect = "acrylic";
export const DEFAULT_HIDE_ON_LAUNCH = true;
export const MAX_HOTKEY_CHARS = 64;

const MODIFIER_TOKENS = new Set(["ctrl", "control", "alt", "shift", "super", "meta"]);
// eslint-disable-next-line no-control-regex
const CONTROL_CHAR_REGEX = /[\u0000-\u001f\u007f-\u009f]/;

const PURE_MODIFIER_KEYS = new Set([
  "Control",
  "Shift",
  "Alt",
  "Meta",
  "AltGraph",
  "OS",
]);

const SPECIAL_CODE_MAP: Record<string, string> = {
  Space: "space",
  Tab: "tab",
  Enter: "enter",
  Backspace: "backspace",
  Delete: "delete",
  Insert: "insert",
  Home: "home",
  End: "end",
  PageUp: "pageup",
  PageDown: "pagedown",
  ArrowUp: "arrowup",
  ArrowDown: "arrowdown",
  ArrowLeft: "arrowleft",
  ArrowRight: "arrowright",
  Backquote: "backquote",
  Minus: "minus",
  Equal: "equal",
  BracketLeft: "bracketleft",
  BracketRight: "bracketright",
  Backslash: "backslash",
  Semicolon: "semicolon",
  Quote: "quote",
  Comma: "comma",
  Period: "period",
  Slash: "slash",
};

const VALID_MAIN_KEYS = new Set<string>([
  ...Object.values(SPECIAL_CODE_MAP),
  ...Array.from({ length: 26 }, (_, i) => String.fromCharCode(97 + i)),
  ...Array.from({ length: 10 }, (_, i) => String(i)),
  ...Array.from({ length: 24 }, (_, i) => `f${i + 1}`),
]);

export interface HotkeyKeyEventLike {
  key: string;
  code?: string;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  metaKey: boolean;
}

export type HotkeyCaptureResult =
  | { ok: true; hotkey: string; display: string }
  | {
      ok: false;
      kind: "modifier-only" | "missing-modifier" | "unsupported";
      error: string;
      previewModifiers?: string[];
    };

export type FieldValidation<T> =
  | { ok: true; value: T }
  | { ok: false; error: string };

export function isValidIconSize(value: unknown): value is IconSize {
  return (
    typeof value === "number" &&
    ALLOWED_ICON_SIZES.includes(value as IconSize)
  );
}

export function isValidBackgroundEffect(
  value: unknown,
): value is BackgroundEffect {
  return (
    typeof value === "string" &&
    ALLOWED_BACKGROUND_EFFECTS.includes(value as BackgroundEffect)
  );
}

function resolveMainKeyToken(key: string, code?: string): string | null {
  if (code) {
    if (SPECIAL_CODE_MAP[code]) {
      return SPECIAL_CODE_MAP[code];
    }
    const letter = /^Key([A-Z])$/.exec(code);
    if (letter) {
      return letter[1].toLowerCase();
    }
    const digit = /^Digit([0-9])$/.exec(code);
    if (digit) {
      return digit[1];
    }
    const fn = /^F([1-9]|1[0-9]|2[0-4])$/.exec(code);
    if (fn) {
      return `f${fn[1]}`;
    }
  }

  if (key === " ") {
    return "space";
  }
  const lower = key.toLowerCase();
  if (VALID_MAIN_KEYS.has(lower)) {
    return lower;
  }
  return null;
}

function collectModifierTokens(event: HotkeyKeyEventLike): string[] {
  const mods: string[] = [];
  if (event.ctrlKey) {
    mods.push("ctrl");
  }
  if (event.altKey) {
    mods.push("alt");
  }
  if (event.shiftKey) {
    mods.push("shift");
  }
  if (event.metaKey) {
    mods.push("super");
  }
  return mods;
}

/** 将键盘事件规范化为后端兼容的快捷键字符串（如 `ctrl+shift+space`），并判定非法组合。 */
export function formatHotkeyFromKeyEvent(
  event: HotkeyKeyEventLike,
): HotkeyCaptureResult {
  const mods = collectModifierTokens(event);
  const code = event.code ?? "";

  if (
    PURE_MODIFIER_KEYS.has(event.key) ||
    /^(Control|Shift|Alt|Meta)(Left|Right)$/.test(code)
  ) {
    return {
      ok: false,
      kind: "modifier-only",
      error: "请继续按下主键（不能仅按修饰键）",
      previewModifiers: mods,
    };
  }

  if (event.key === "Escape" || code === "Escape") {
    return {
      ok: false,
      kind: "unsupported",
      error: "Esc 保留用于取消与关闭，不能作为全局快捷键",
    };
  }

  if (mods.length === 0) {
    return {
      ok: false,
      kind: "missing-modifier",
      error: "必须包含至少一个修饰键（Ctrl / Alt / Shift）",
    };
  }

  const mainKey = resolveMainKeyToken(event.key, event.code);
  if (!mainKey) {
    return {
      ok: false,
      kind: "unsupported",
      error: `不支持的按键「${event.key || code || "未知"}」，请使用字母、数字、空格或功能键`,
    };
  }

  const hotkey = [...mods, mainKey].join("+");
  return {
    ok: true,
    hotkey,
    display: formatHotkeyDisplay(hotkey),
  };
}

/** 将规范快捷键字符串格式化为界面展示标签（例如 `ctrl+shift+space` -> `Ctrl + Shift + Space`）。 */
export function formatHotkeyDisplay(hotkey: string): string {
  const labelMap: Record<string, string> = {
    ctrl: "Ctrl",
    control: "Ctrl",
    alt: "Alt",
    shift: "Shift",
    super: "Win",
    meta: "Win",
    space: "Space",
    enter: "Enter",
    tab: "Tab",
    backspace: "Backspace",
    delete: "Delete",
    insert: "Insert",
    home: "Home",
    end: "End",
    pageup: "PageUp",
    pagedown: "PageDown",
    arrowup: "Up",
    arrowdown: "Down",
    arrowleft: "Left",
    arrowright: "Right",
    backquote: "`",
    minus: "-",
    equal: "=",
    bracketleft: "[",
    bracketright: "]",
    backslash: "\\",
    semicolon: ";",
    quote: "'",
    comma: ",",
    period: ".",
    slash: "/",
  };

  return hotkey
    .split("+")
    .map((part) => {
      const lower = part.trim().toLowerCase();
      if (labelMap[lower]) {
        return labelMap[lower];
      }
      if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) {
        return lower.toUpperCase();
      }
      return lower.length === 1 ? lower.toUpperCase() : lower;
    })
    .join(" + ");
}

/** 前端镜像校验快捷键字符串（与后端 `storage::validate_hotkey_string` 保持一致）。 */
export function validateHotkeyString(raw: string): FieldValidation<string> {
  if (CONTROL_CHAR_REGEX.test(raw)) {
    return { ok: false, error: "快捷键格式无效：不能包含控制字符" };
  }
  const trimmed = raw.trim();
  if (trimmed.length === 0 || [...trimmed].length > MAX_HOTKEY_CHARS) {
    return { ok: false, error: "快捷键格式无效：不能为空或过长" };
  }

  const parts = trimmed
    .split("+")
    .map((p) => p.trim().toLowerCase());
  if (parts.length < 2 || parts.some((p) => p.length === 0)) {
    return {
      ok: false,
      error: "快捷键必须包含修饰键与主键（例如 ctrl+shift+space）",
    };
  }

  const seenMods = new Set<string>();
  const mainKeys: string[] = [];
  for (const token of parts) {
    if (MODIFIER_TOKENS.has(token)) {
      const canonicalMod =
        token === "control" ? "ctrl" : token === "meta" ? "super" : token;
      if (seenMods.has(canonicalMod)) {
        return { ok: false, error: "快捷键中包含重复的修饰键" };
      }
      seenMods.add(canonicalMod);
    } else if (VALID_MAIN_KEYS.has(token)) {
      mainKeys.push(token);
    } else {
      return { ok: false, error: `无法识别的快捷键键值「${token}」` };
    }
  }

  if (seenMods.size === 0) {
    return { ok: false, error: "快捷键必须包含至少一个修饰键（Ctrl / Alt / Shift）" };
  }
  if (mainKeys.length !== 1) {
    return { ok: false, error: "快捷键必须且只能包含一个主键" };
  }

  const orderedMods = ["ctrl", "alt", "shift", "super"].filter((m) =>
    seenMods.has(m),
  );
  return {
    ok: true,
    value: [...orderedMods, mainKeys[0]].join("+"),
  };
}

/** 前端镜像校验 `PartialSettings` 提交负载。 */
export function validatePartialSettings(
  partial: PartialSettings,
): FieldValidation<PartialSettings> {
  const clean: PartialSettings = {};

  if (partial.hotkey !== undefined) {
    const checked = validateHotkeyString(partial.hotkey);
    if (!checked.ok) {
      return checked;
    }
    clean.hotkey = checked.value;
  }

  if (partial.icon_size !== undefined) {
    if (!isValidIconSize(partial.icon_size)) {
      return {
        ok: false,
        error: `图标大小档位无效（仅支持 64 / 80 / 96 / 112）`,
      };
    }
    clean.icon_size = partial.icon_size;
  }

  if (partial.background_effect !== undefined) {
    const normalized = String(partial.background_effect).trim().toLowerCase();
    if (!isValidBackgroundEffect(normalized)) {
      return {
        ok: false,
        error: `背景效果无效（仅支持 acrylic / mica / fallback）`,
      };
    }
    clean.background_effect = normalized;
  }

  if (partial.hide_on_launch !== undefined) {
    if (typeof partial.hide_on_launch !== "boolean") {
      return { ok: false, error: "启动后隐藏必须为布尔值" };
    }
    clean.hide_on_launch = partial.hide_on_launch;
  }

  return { ok: true, value: clean };
}
