/// Оболочка приложения: кастомный тайтбар одной линией ([бургер][имя окна]
/// … [кнопки окна]), оверлей-drawer навигации, зона контента с анимацией
/// переходов вкладок (AnimatePresence + spring), подписки на события бэкенда
/// (state / ui-cmd), оверлей обновления.
///
/// Единый источник правды — AppStateDto из бэкенда: первичный app_state(),
/// далее снимки из события "state" и ответы команд.

import { useEffect, useState } from "react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Menu, X } from "lucide-react";

import { NavDrawer, type Tab } from "./components/Drawer";
import { WindowControls } from "./components/Titlebar";
import { UpdatePrompt } from "./components/UpdatePrompt";
import { IconButton } from "./components/ui";
import { StatusPage } from "./pages/StatusPage";
import { SettingsPage } from "./pages/SettingsPage";
import { HistoryPage } from "./pages/HistoryPage";
import { api } from "./lib/api";
import type { AppStateDto } from "./types";

export default function App() {
  const [state, setState] = useState<AppStateDto | null>(null);
  const [tab, setTab] = useState<Tab>("status");
  const [drawerOpen, setDrawerOpen] = useState(false);
  // Введённый код подключения живёт здесь: SettingsPage размонтируется при
  // смене вкладки — локальный useState терял набранный текст.
  const [connectCode, setConnectCode] = useState("");
  const reduced = useReducedMotion();

  // Первичный снимок + подписки на события.
  useEffect(() => {
    let alive = true;
    const unlisteners: Promise<UnlistenFn>[] = [
      // Полный снимок состояния — источник правды для всего UI.
      listen<AppStateDto>("state", (e) => alive && setState(e.payload)),
      // Трей / второй экземпляр: показать и сфокусировать окно.
      listen<{ cmd: string }>("ui-cmd", () => {
        const win = api.window;
        void win.unminimize();
        void win.show();
        void win.setFocus();
      }),
    ];
    void api.appState().then((s) => alive && setState(s));
    return () => {
      alive = false;
      void unlisteners.forEach((p) => p.then((f) => f()));
    };
  }, []);

  // Модальность ввода для HIG-кольца фокуса: ring показывается только при
  // клавиатурной навигации. Chromium восстанавливает :focus-visible у
  // последнего сфокусированного элемента при возврате фокуса окну (клик по
  // панели задач, setFocus из ui-cmd) — в pointer-режиме кольцо гасится
  // правилом [data-input="pointer"] в index.css.
  useEffect(() => {
    const markPointer = () => {
      document.documentElement.dataset.input = "pointer";
    };
    const markKeyboard = () => {
      document.documentElement.dataset.input = "keyboard";
    };
    window.addEventListener("pointerdown", markPointer, true);
    window.addEventListener("keydown", markKeyboard, true);
    return () => {
      window.removeEventListener("pointerdown", markPointer);
      window.removeEventListener("keydown", markKeyboard);
    };
  }, []);

  // Клик по пункту навигации: переключить вкладку + закрыть drawer.
  const selectTab = (next: Tab) => {
    setTab(next);
    setDrawerOpen(false);
  };

  // Силуэт окна: rounded-lg (8 px) + overflow-hidden — контент, drawer и
  // оверлеи режутся по радиусу; радиус = DWMWCP_ROUND у Mica-backdrop.
  return (
    <div className="mica-layer relative flex h-full flex-col overflow-hidden rounded-lg">
      {/* Тайтбар — одна горизонтальная линия: [бургер][имя приложения] …
          [кнопки управления окном]. Вся полоса — drag-зона (кнопки ловят
          собственные клики). Имя приложения живёт только здесь (как заголовок
          окна), версия — только в футере drawer. */}
      <header
        className="flex h-11 shrink-0 items-center gap-1 pr-2 pl-2.5"
        data-tauri-drag-region
      >
        <IconButton
          id="drawer-burger"
          title="Меню"
          aria-label={drawerOpen ? "Закрыть меню" : "Открыть меню"}
          aria-expanded={drawerOpen}
          onClick={() => setDrawerOpen((v) => !v)}
        >
          {/* Иконка бургера ⇄ крестик: короткий spring-поворот при смене. */}
          <motion.span
            key={drawerOpen ? "close" : "open"}
            initial={
              reduced
                ? { opacity: 0 }
                : { opacity: 0, rotate: drawerOpen ? -90 : 90, scale: 0.6 }
            }
            animate={{ opacity: 1, rotate: 0, scale: 1 }}
            transition={
              reduced
                ? { duration: 0 }
                : { type: "spring", stiffness: 420, damping: 28 }
            }
            className="flex items-center justify-center"
          >
            {drawerOpen ? (
              <X size={16} strokeWidth={1.8} />
            ) : (
              <Menu size={16} strokeWidth={1.8} />
            )}
          </motion.span>
        </IconButton>

        <div data-tauri-drag-region className="min-w-0 flex-1 truncate">
          <span className="text-[13px] font-semibold tracking-tight text-text">
            MMChecker
          </span>
        </div>

        <WindowControls />
      </header>

      {/* Контент: у каждой страницы свой скролл-контейнер — прокрутка не
          переезжает между вкладками (новая страница всегда с нуля);
          история — own-scroll таблица без внешнего скролла.
          scrollbar-gutter: stable резервирует место под скроллбар — появление/
          исчезновение скролла при смене вкладок разной высоты не сдвигает
          layout (фикс «прыжка контейнера»).
          AnimatePresence mode="popLayout": уходящая страница позиционируется
          absolute и гасится ПОВЕРХ входящей — кроссфейд без пустого gap-а
          (mode="wait"+spring оставлял контент пустым ~0.5 с — тот самый
          «прыжок контейнера»). */}
      <main className="relative min-h-0 flex-1">
        {!state ? (
          <div className="flex h-full items-center justify-center text-[13px] text-text-2">
            Загрузка…
          </div>
        ) : (
          <AnimatePresence mode="popLayout" initial={false}>
            <motion.div
              key={tab}
              initial={reduced ? { opacity: 0 } : { opacity: 0, y: 10 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reduced ? { opacity: 0 } : { opacity: 0, y: -8 }}
              transition={
                reduced
                  ? { duration: 0 }
                  : { type: "spring", stiffness: 340, damping: 30 }
              }
              className={
                tab === "history"
                  ? "flex h-full min-h-0 flex-col px-5 pb-4"
                  : // Статус: собственный скролл-контейнер; hero центрируется
                    // my-auto (StatusPage), при переполнении margin-ы
                    // схлопываются в 0 — контент прижимается к верху.
                    tab === "status"
                    ? "flex h-full flex-col overflow-y-auto px-5 pt-1.5 pb-5 [scrollbar-gutter:stable]"
                    : "h-full overflow-y-auto px-5 pt-1.5 pb-5 [scrollbar-gutter:stable]"
              }
            >
              {tab === "status" && (
                <StatusPage state={state} onState={setState} onTab={setTab} />
              )}
              {tab === "settings" && (
                <SettingsPage
                  state={state}
                  onState={setState}
                  connectCode={connectCode}
                  onConnectCode={setConnectCode}
                />
              )}
              {tab === "history" && <HistoryPage />}
            </motion.div>
          </AnimatePresence>
        )}

        {/* Краевые затухания: контент у тайтбара и у низа окна растворяется
            в фоне корня (мягкая кромка вместо прямой). Поверх контента и
            скролла, под drawer (z-30/40) и UpdatePrompt (z-50). */}
        <div className="edge-fade edge-fade-top" aria-hidden />
        <div className="edge-fade edge-fade-bottom" aria-hidden />

        {/* Оверлей-drawer: под тайтбаром, поверх контента. */}
        {state && (
          <NavDrawer
            open={drawerOpen}
            tab={tab}
            onTab={selectTab}
            onClose={() => setDrawerOpen(false)}
            version={state.version}
          />
        )}
      </main>

      {/* Оверлей «Доступно обновление» — поверх всего, блокер кликов. */}
      {state && <UpdatePrompt state={state} onState={setState} />}
    </div>
  );
}