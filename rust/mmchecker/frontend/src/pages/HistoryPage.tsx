/// Страница «История» — порт draw_history_page / HistoryWindow: таблица
/// «Время / Игра / Результат» (заголовки 11 secondary + hairline), строки 24 px
/// (время mono 12 secondary, игра primary, результат secondary, ellipsis),
/// зебра у чётных, скролл, пусто → «Действий нет».
///
/// Данные: get_history() при монтировании + перезапрос на события monitor /
/// notify-result (бэкенд добавляет запись при MatchNotify).

import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { History } from "lucide-react";

import { api } from "../lib/api";
import type { HistoryEntry, MonitorEventDto } from "../types";

const COLS = "grid-cols-[160px_180px_minmax(0,1fr)]";

export function HistoryPage() {
  const [entries, setEntries] = useState<HistoryEntry[]>([]);

  useEffect(() => {
    let alive = true;
    const reload = () => void api.getHistory().then((e) => alive && setEntries(e));
    reload();

    // Перезапрос на новые события (матч найден / результат отправки).
    const unlistenMonitor = listen<MonitorEventDto>("monitor", (e) => {
      if (e.payload.event === "match") reload();
    });
    const unlistenNotify = listen("notify-result", () => reload());

    return () => {
      alive = false;
      void unlistenMonitor.then((f) => f());
      void unlistenNotify.then((f) => f());
    };
  }, []);

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Заголовки колонок: 11, medium, secondary + hairline-каёмка. */}
      <div
        className={`grid ${COLS} shrink-0 border-b border-hairline text-[11px] font-medium text-text-2`}
      >
        <div className="px-3 py-[7px]">Время</div>
        <div className="px-3 py-[7px]">Игра</div>
        <div className="px-3 py-[7px]">Результат</div>
      </div>

      {/* Строки: 28 px (мин. хит-зона desktop по HIG accessibility),
          зебра у чётных, hover-подсветка, ellipsis по колонкам.
          scrollbar-gutter: stable — скроллбар не сдвигает колонки. */}
      <div className="min-h-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
        {entries.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 text-text-2">
            <History size={28} strokeWidth={1.5} className="text-text-3" aria-hidden />
            <span className="text-[13px]">Действий нет</span>
          </div>
        ) : (
          <ul>
            {entries.map((e, i) => (
              <li
                key={`${e.time}-${i}`}
                className={`grid h-7 items-center transition-colors duration-75 hover:bg-hover/60 ${COLS} text-[12px] ${
                  i % 2 === 1 ? "bg-zebra" : ""
                }`}
              >
                <span className="truncate px-3 font-mono text-text-2">{e.time}</span>
                <span className="truncate px-3 text-text">{e.game}</span>
                <span className="truncate px-3 text-text-2">{e.result}</span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
