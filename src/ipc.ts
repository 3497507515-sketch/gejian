import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const EVENT_WINDOW_SHOWN = "gejian://shown";
export const EVENT_HIDE_REQUESTED = "gejian://hide-requested";
export const EVENT_HOTKEY_TOGGLE = "gejian://hotkey-toggle";
export const EVENT_AUTOSTART_CHANGED = "gejian://autostart-changed";

export type BackgroundEffect = "acrylic" | "mica" | "fallback";
export type IconSize = 64 | 80 | 96 | 112;

export interface SettingsData {
  schema_version: number;
  hotkey: string;
  icon_size: IconSize;
  background_effect: BackgroundEffect;
  hide_on_launch: boolean;
}

export interface PartialSettings {
  hotkey?: string;
  icon_size?: IconSize;
  background_effect?: BackgroundEffect;
  hide_on_launch?: boolean;
}

export interface AppItem {
  id: string;
  name: string;
  icon: string;
}

export interface LayoutAppItem {
  type: "app";
  id: string;
}

export interface LayoutFolderItem {
  type: "folder";
  id: string;
  name: string;
  children: string[];
}

export type LayoutItem = LayoutAppItem | LayoutFolderItem;

export interface ScanStats {
  total: number;
  skipped: number;
  deduplicated: number;
  filtered: number;
  iconExtracted: number;
  iconFallback: number;
}

export interface AppListResponse {
  apps: AppItem[];
  layout: LayoutItem[];
  stats: ScanStats;
}

export interface AppStatus {
  hotkey_registered: boolean;
  hotkey: string;
  autostart_enabled: boolean;
  background_effect: BackgroundEffect | string;
  settings: SettingsData;
  settings_warnings: string[];
}

export function listApps(): Promise<AppListResponse> {
  return invoke<AppListResponse>("list_apps");
}

export function rescanApps(): Promise<AppListResponse> {
  return invoke<AppListResponse>("rescan_apps");
}

export function launchApp(id: string): Promise<void> {
  return invoke<void>("launch_app", { id });
}

export function getAppStatus(): Promise<AppStatus> {
  return invoke<AppStatus>("get_app_status");
}

export function updateSettings(partial: PartialSettings): Promise<AppStatus> {
  return invoke<AppStatus>("update_settings", { partial });
}

export function setAutostart(enabled: boolean): Promise<boolean> {
  return invoke<boolean>("set_autostart", { enabled });
}

export function hideWindow(): Promise<void> {
  return invoke<void>("hide_window");
}

export function saveLayout(items: LayoutItem[]): Promise<void> {
  return invoke<void>("save_layout", { items });
}

export async function listenWindowShown(handler: () => void): Promise<void> {
  await listen(EVENT_WINDOW_SHOWN, () => {
    handler();
  });
}

export async function listenHideRequested(handler: () => void): Promise<void> {
  await listen(EVENT_HIDE_REQUESTED, () => {
    handler();
  });
}

export async function listenHotkeyToggle(handler: () => void): Promise<void> {
  await listen(EVENT_HOTKEY_TOGGLE, () => {
    handler();
  });
}

export async function listenAutostartChanged(
  handler: (enabled: boolean) => void,
): Promise<void> {
  await listen<boolean>(EVENT_AUTOSTART_CHANGED, (event) => {
    if (typeof event.payload === "boolean") {
      handler(event.payload);
    }
  });
}
