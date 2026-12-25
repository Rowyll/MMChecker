/// Оверлей-drawer (навигация компактного окна): выезжающая панель поверх
/// контента (spring-slide слева), backdrop затемняет + блурит (клик закрывает),
/// Escape закрывает, клик по пункту навигации закрывает drawer и переключает
/// вкладку. Внутри: навигация с активным индикатором (layoutId spring) и
/// футер — версия приложения (единственное место, где она живёт) + dev-панель
/// (только DEV). Панель — drag-зона окна (паттерн старого сайдбара).

import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { Activity, History, Settings } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { LucideIcon } from "lucide-react";

import { api } from "../lib/api";
import { cn } from "./ui";

export type Tab = "status" | "settings" | "history";

const TABS: { id: Tab; label: string; icon: LucideIcon }[] = [
  { id: "status", label: "Статус", icon: Activity },
  { id: "settings", label: "Настройки", icon: Settings },
  { id: "history", label: "История", icon: History },
];

export function NavDrawer({
  open,
  tab,
  onTab,
  onClose,
  version,
}: {
  open: boolean;
  tab: Tab;
  onTab: (next: Tab) => void;
  onClose: () => void;
  version: string;
}) {
  const reduced = useReducedMotion();
  const panelRef = useRef<HTMLDivElement>(null);
  // onClose через ref: эффект зависит только от open и не пере-фокусирует
  // панель на каждый ре-рендер (клик по пункту меняет tab → ре-рендер).
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  // Escape закрывает; при открытии фокус уходит в панель, при закрытии —
  // возвращается бургеру (клавиатурная навигация не теряет контекст).
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeRef.current();
    };
    window.addEventListener("keydown", onKey);
    panelRef.current?.focus({ preventScroll: true });
    return () => {
      window.removeEventListener("keydown", onKey);
      document.getElementById("drawer-burger")?.focus({ preventScroll: true });
    };
  }, [open]);

  return (
    <AnimatePresence>
      {open && (
        <>
          {/* Backdrop: затемнение + лёгкий blur, клик — закрытие. */}
          <motion.div
            key="drawer-backdrop"
            className="absolute inset-0 z-30 bg-black/40 backdrop-blur-[2px]"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: reduced ? 0 : 0.18 }}
            onClick={onClose}
            aria-hidden
          />

          {/* Панель: spring-выезд слева (дух macOS-drawer), матовое стекло,
              hairline + тень поверх контента. Под тайтбаром — бургер и кнопки
              окна остаются видимы и кликабельны. */}
          <motion.div
            key="drawer-panel"
            ref={panelRef}
            role="dialog"
            aria-modal="true"
            aria-label="Меню"
            tabIndex={-1}
            data-tauri-drag-region
            initial={reduced ? { opacity: 0 } : { x: "-100%" }}
            animate={reduced ? { opacity: 1 } : { x: 0 }}
            // Уход: slide + dissolve на одном таймлайне. Без opacity-гасения
            // тень панели (box-shadow уезжает вместе с ней, но её blur
            // вылезает за уехавший край) жила до unmount'а — «тень после
            // панели»; fade 0.25 s ≤ exit-backdrop'а не нужен и короче
            // spring-а: к моменту, когда панель визуально ушла, тень уже
            // погашена.
            exit={reduced ? { opacity: 0 } : { x: "-100%", opacity: 0 }}
            transition={
              reduced
                ? { duration: 0 }
                : {
                    type: "spring",
                    stiffness: 360,
                    damping: 32,
                    opacity: { duration: 0.25, ease: "easeIn" },
                  }
            }
            className="absolute inset-y-0 left-0 z-40 flex w-[264px] flex-col border-r border-hairline bg-surface/85 shadow-pop outline-none backdrop-blur-2xl"
          >
            {/* Навигация: активный пункт — surface-2 подложка + акцентный
                индикатор (layoutId spring переезжает между пунктами). */}
            <nav className="flex flex-col gap-1 px-2.5 pt-2.5">
              {TABS.map(({ id, label, icon: Icon }) => {
                const active = tab === id;
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => onTab(id)}
                    aria-current={active ? "page" : undefined}
                    className={cn(
                      "relative flex cursor-pointer items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[13px] font-medium",
                      "transition-colors duration-100 outline-none focus-visible:ring-2 focus-visible:ring-accent/60",
                      active ? "text-text" : "text-text-2 hover:bg-surface-2/60 hover:text-text",
                    )}
                  >
                    {active && (
                      <motion.span
                        layoutId="nav-active-bg"
                        className="absolute inset-0 rounded-lg bg-surface-2"
                        transition={
                          reduced ? { duration: 0 } : { type: "spring", stiffness: 420, damping: 34 }
                        }
                      />
                    )}
                    {active && (
                      <motion.span
                        layoutId="nav-active-bar"
                        className="absolute top-1/2 -left-1 h-4 w-[3px] -translate-y-1/2 rounded-full bg-accent"
                        transition={
                          reduced ? { duration: 0 } : { type: "spring", stiffness: 420, damping: 34 }
                        }
                      />
                    )}
                    <Icon size={15} strokeWidth={active ? 2.2 : 1.8} className="relative z-10" />
                    <span className="relative z-10">{label}</span>
                  </button>
                );
              })}
            </nav>

            {/* Низ: dev-панель (только import.meta.env.DEV) + версия —
                единственное место, где живёт версия приложения. */}
            <div className="mt-auto">
              {import.meta.env.DEV && <DebugPanel />}
              <div className="px-4 pt-2 pb-4 font-mono text-[10.5px] text-text-3">
                {version}
              </div>
            </div>
          </motion.div>
        </>
      )}
    </AnimatePresence>
  );
}

/**
 * Debug-хуки непроверенных состояний (только dev-сборка; команды
 * debug_force_* существуют лишь под cfg(debug_assertions)). Ответ уходит
 * событием `state` — App обновится сам, onState не нужен.
 *
 * Визуально тихая (HIG simplicity): без рамки-карточки и фона — служебный
 * инструмент, не контент; контраст приглушён, хит-зоны кнопок сохранены.
 */
function DebugPanel() {
  const [game, setGame] = useState("Dota 2");
  const btn =
    "rounded-md px-2 py-1.5 text-[10.5px] text-text-3 " +
    "transition-colors duration-100 hover:bg-hover hover:text-text";
  return (
    <div className="mx-2.5 mb-1 flex flex-col gap-1 px-1 pt-1 opacity-70 transition-opacity duration-150 hover:opacity-100">
      <span className="text-[9px] font-semibold tracking-widest text-text-3">
        DEBUG
      </span>
      <input
        value={game}
        onChange={(e) => setGame(e.target.value)}
        spellCheck={false}
        aria-label="Имя игры"
        className="w-full rounded-md border border-hairline bg-transparent px-2 py-1 text-[11px] text-text-2 outline-none transition-colors focus:border-accent focus:text-text"
      />
      <div className="grid grid-cols-2 gap-0.5">
        <button type="button" className={btn} onClick={() => void api.debugForceUpdate("v99.0.0")}>
          Обновление
        </button>
        <button type="button" className={btn} onClick={() => void api.debugForceGame(game, true)}>
          Игра вкл
        </button>
        <button type="button" className={btn} onClick={() => void api.debugForceGame(game, false)}>
          Игра выкл
        </button>
      </div>
    </div>
  );
}