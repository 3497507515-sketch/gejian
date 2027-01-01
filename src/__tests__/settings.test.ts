import { describe, expect, it } from "vitest";
import {
  formatHotkeyDisplay,
  formatHotkeyFromKeyEvent,
  isValidBackgroundEffect,
  isValidIconSize,
  validateHotkeyString,
  validatePartialSettings,
} from "../settings";

describe("设置校验与快捷键录制格式化纯逻辑（settings.ts）", () => {
  it("将合法按键事件格式化为规范快捷键字符串与界面展示标签", () => {
    expect(
      formatHotkeyFromKeyEvent({
        key: " ",
        code: "Space",
        ctrlKey: true,
        shiftKey: true,
        altKey: false,
        metaKey: false,
      }),
    ).toEqual({
      ok: true,
      hotkey: "ctrl+shift+space",
      display: "Ctrl + Shift + Space",
    });

    // Shift+1 时 key 为 "!"，按物理 code 正确归约为 "1"
    expect(
      formatHotkeyFromKeyEvent({
        key: "!",
        code: "Digit1",
        ctrlKey: true,
        shiftKey: true,
        altKey: false,
        metaKey: false,
      }),
    ).toEqual({
      ok: true,
      hotkey: "ctrl+shift+1",
      display: "Ctrl + Shift + 1",
    });

    expect(
      formatHotkeyFromKeyEvent({
        key: "l",
        code: "KeyL",
        ctrlKey: true,
        altKey: true,
        shiftKey: false,
        metaKey: false,
      }),
    ).toEqual({
      ok: true,
      hotkey: "ctrl+alt+l",
      display: "Ctrl + Alt + L",
    });

    expect(formatHotkeyDisplay("alt+f2")).toBe("Alt + F2");
  });

  it("拒绝纯修饰键与无修饰键的普通键组合", () => {
    const pureCtrl = formatHotkeyFromKeyEvent({
      key: "Control",
      code: "ControlLeft",
      ctrlKey: true,
      altKey: false,
      shiftKey: false,
      metaKey: false,
    });
    expect(pureCtrl.ok).toBe(false);
    if (!pureCtrl.ok) {
      expect(pureCtrl.kind).toBe("modifier-only");
      expect(pureCtrl.previewModifiers).toEqual(["ctrl"]);
    }

    const plainLetter = formatHotkeyFromKeyEvent({
      key: "a",
      code: "KeyA",
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      metaKey: false,
    });
    expect(plainLetter.ok).toBe(false);
    if (!plainLetter.ok) {
      expect(plainLetter.kind).toBe("missing-modifier");
    }

    const plainSpace = formatHotkeyFromKeyEvent({
      key: " ",
      code: "Space",
      ctrlKey: false,
      altKey: false,
      shiftKey: false,
      metaKey: false,
    });
    expect(plainSpace.ok).toBe(false);
    if (!plainSpace.ok) {
      expect(plainSpace.kind).toBe("missing-modifier");
    }

    const esc = formatHotkeyFromKeyEvent({
      key: "Escape",
      code: "Escape",
      ctrlKey: true,
      altKey: false,
      shiftKey: false,
      metaKey: false,
    });
    expect(esc.ok).toBe(false);
    if (!esc.ok) {
      expect(esc.kind).toBe("unsupported");
    }
  });

  it("镜像校验快捷键字符串、四档图标大小、三档背景效果与 PartialSettings", () => {
    expect(validateHotkeyString(" Ctrl + Alt + K ")).toEqual({
      ok: true,
      value: "ctrl+alt+k",
    });
    expect(validateHotkeyString("ctrl+shift").ok).toBe(false);
    expect(validateHotkeyString("a").ok).toBe(false);
    expect(validateHotkeyString("ctrl+ctrl+a").ok).toBe(false);
    expect(validateHotkeyString("ctrl+unknownkey").ok).toBe(false);

    for (const validSize of [64, 80, 96, 112]) {
      expect(isValidIconSize(validSize)).toBe(true);
    }
    expect(isValidIconSize(72)).toBe(false);
    expect(isValidIconSize("96")).toBe(false);

    for (const validBg of ["acrylic", "mica", "fallback"]) {
      expect(isValidBackgroundEffect(validBg)).toBe(true);
    }
    expect(isValidBackgroundEffect("blur")).toBe(false);

    expect(
      validatePartialSettings({
        hotkey: "Alt+Shift+P",
        icon_size: 80,
        background_effect: "mica",
        hide_on_launch: false,
      }),
    ).toEqual({
      ok: true,
      value: {
        hotkey: "alt+shift+p",
        icon_size: 80,
        background_effect: "mica",
        hide_on_launch: false,
      },
    });

    expect(validatePartialSettings({ icon_size: 128 as never }).ok).toBe(false);
    expect(
      validatePartialSettings({ background_effect: "glass" as never }).ok,
    ).toBe(false);
    expect(validatePartialSettings({ hotkey: "space" }).ok).toBe(false);
  });
});
