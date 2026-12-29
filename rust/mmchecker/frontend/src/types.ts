/// DTO-типы, зеркалящие Rust (state.rs) — для типизированных invoke/событий.

export interface StatusDto {
  kind: "idle" | "accent" | "success";
  title: string;
  subtitle: string;
  current_game: string;
  game_running: boolean;
}

export interface UpdateDto {
  tag: string;
}

export interface AppStateDto {
  autostart_enabled: boolean;
  minimize_to_tray: boolean;
  start_in_background: boolean;
  tracking_enabled: boolean;
  server_url: string;
  linked_code: string;
  skipped_update_tag: string;
  auto_pause_during_game: boolean;
  status: StatusDto;
  current_game: string;
  game_running: boolean;
  version: string;
  busy: "none" | "connect" | "test" | "check_updates" | "install_update";
  result_text: string;
  result_kind: "secondary" | "idle" | "success" | "error";
  /** Подсказка «Неверный код» (порт conn_override). */
  connection_note: string | null;
  /** Сервер недоступен: отслеживание на паузе до восстановления связи. */
  connection_lost: boolean;
  update_status: string | null;
  /** Семантика цвета update_status (порт цветов set_update_status). */
  update_kind: "secondary" | "idle" | "success" | "error";
  update_available: UpdateDto | null;
  has_update: boolean;
  /** Ошибка последней установки — в оверлее, пока «Да» нажимаема заново. */
  install_error: string | null;
}

export interface HistoryEntry {
  time: string;
  game: string;
  result: string;
}

export interface MonitorEventDto {
  event: "started" | "stopped" | "match";
  game?: string;
}

export type ResultKind = AppStateDto["result_kind"];
