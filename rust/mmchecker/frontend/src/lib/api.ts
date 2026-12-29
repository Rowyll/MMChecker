import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { AppStateDto, HistoryEntry } from "../types";

export interface BackendApi {
  appState(): Promise<AppStateDto>;
  connect(code: string): Promise<AppStateDto>;
  disconnect(): Promise<AppStateDto>;
  /** Ручная проверка связи с сервером (клик по «Нет соединения»). */
  checkConnection(): Promise<AppStateDto>;
  sendTest(): Promise<AppStateDto>;
  setTracking(on: boolean): Promise<AppStateDto>;
  setSetting(patch: Record<string, unknown>): Promise<AppStateDto>;
  checkUpdates(manual: boolean): Promise<AppStateDto>;
  installUpdate(): Promise<AppStateDto>;
  dismissUpdate(action: "skip" | "never"): Promise<AppStateDto>;
  getHistory(): Promise<HistoryEntry[]>;
  openDataFolder(): Promise<void>;
  openBot(): Promise<void>;
  openGithub(): Promise<void>;
  /** Перекрашивает Mica/Acrylic под выбранную тему (команда set_theme). */
  setTheme(dark: boolean): Promise<void>;
  /** Debug-сборка: подставляет обновление для проверки оверлея. */
  debugForceUpdate(tag: string): Promise<AppStateDto>;
  /** Debug-сборка: подставляет/сбрасывает запущенную игру. */
  debugForceGame(name: string, running: boolean): Promise<AppStateDto>;
  window: ReturnType<typeof getCurrentWindow>;
}

export const api: BackendApi = {
  appState: () => invoke<AppStateDto>("app_state"),
  connect: (code) => invoke<AppStateDto>("connect", { code }),
  disconnect: () => invoke<AppStateDto>("disconnect"),
  checkConnection: () => invoke<AppStateDto>("check_connection"),
  sendTest: () => invoke<AppStateDto>("send_test"),
  setTracking: (on) => invoke<AppStateDto>("set_tracking", { on }),
  setSetting: (patch) => invoke<AppStateDto>("set_setting", { patch }),
  checkUpdates: (manual) => invoke<AppStateDto>("check_updates", { manual }),
  installUpdate: () => invoke<AppStateDto>("install_update"),
  dismissUpdate: (action) => invoke<AppStateDto>("dismiss_update", { action }),
  getHistory: () => invoke<HistoryEntry[]>("get_history"),
  openDataFolder: () => invoke<void>("open_data_folder"),
  openBot: () => invoke<void>("open_bot"),
  openGithub: () => invoke<void>("open_github"),
  setTheme: (dark) => invoke<void>("set_theme", { dark }),
  debugForceUpdate: (tag) => invoke<AppStateDto>("debug_force_update", { tag }),
  debugForceGame: (name, running) =>
    invoke<AppStateDto>("debug_force_game", { name, running }),
  window: getCurrentWindow(),
};
