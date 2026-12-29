/// Страница «Статус» — порт draw_main_page / MainPage:
/// карточка статуса (орб 108 + заголовок + подзаголовок), клик по карточке =
/// on_status_button (не привязан → Настройки; потеря связи → ручная проверка;
/// иначе вкл/выкл отслеживания),
/// единый плотный блок под карточкой (строка игры + Telegram + ссылка
/// «История событий»). Имя приложения и версия на странице не дублируются
/// (имя — только в тайтбаре, версия — только в футере drawer).

import { AnimatePresence, motion, useReducedMotion } from "framer-motion";

import { Orb, orbState } from "../components/Orb";
import { Card, Hint, Link } from "../components/ui";
import { api } from "../lib/api";
import type { AppStateDto } from "../types";
import type { Tab } from "../components/Drawer";

export function StatusPage({
  state,
  onState,
  onTab,
}: {
  state: AppStateDto;
  onState: (next: AppStateDto) => void;
  onTab: (tab: Tab) => void;
}) {
  const reduced = useReducedMotion();
  const linked = state.linked_code.trim().length > 0;

  // Порт on_status_button: без подключения — открыть настройки; потеря
  // связи — ручная проверка сервера; иначе переключить отслеживание.
  const onStatusButton = () => {
    if (!linked) {
      onTab("settings");
      return;
    }
    if (state.connection_lost) {
      void api.checkConnection().then(onState);
      return;
    }
    void api.setTracking(!state.tracking_enabled).then(onState);
  };

  // Цвет заголовка статуса (порт status_title_color).
  const titleClass =
    state.status.kind === "success"
      ? "text-success"
      : state.status.kind === "accent"
        ? "text-accent-text"
        : "text-text";

  const orb = orbState(linked, state.tracking_enabled, state.connection_lost);

  return (
    // my-auto внутри flex-скролл-контейнера страницы (App.tsx): центрирование
    // по вертикали, когда есть место; при нехватке — margin-ы схлопываются в 0
    // и страница прижимается к верху со скроллом (без клиппинга верха).
    <div className="my-auto flex w-full flex-col gap-5">
      {/* ----- Карточка статуса (hero): крупное присутствие — padding 32 px,
              орб 108 px, заголовок 20 px. p-8! перекрывает базовый padding
              Card (14×18): без ! базовое правило побеждает по порядку в
              CSS. Внешний воздух до footer-блока — gap-5 (HIG breathing
              room между блоками сохранён). ----- */}
      <Card onClick={onStatusButton} className="flex items-center gap-6 p-8!">
        <Orb state={orb} onClick={onStatusButton} size={108} />
        <div className="min-w-0">
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={state.status.title}
              initial={reduced ? { opacity: 0 } : { opacity: 0, y: 5 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reduced ? { opacity: 0 } : { opacity: 0, y: -5 }}
              transition={{ duration: reduced ? 0 : 0.22, ease: "easeOut" }}
            >
              <div
                className={`text-xl font-semibold tracking-tight ${titleClass}`}
              >
                {state.status.title}
              </div>
              <div className="mt-1 text-sm leading-5 text-text-2">
                {state.status.subtitle}
              </div>
            </motion.div>
          </AnimatePresence>
        </div>
      </Card>

      {/* ----- Единый плотный блок под карточкой: строка игры (если есть) +
              состояние Telegram + ссылка «История событий».Gap 8 px внутри
              группы — один визуальный слой, а не три разрозненных; общий X
              с краем карточки. ----- */}
      <div className="flex flex-col gap-2">
        {/* Строка об игре (AccentSoft + живая точка) */}
        <AnimatePresence initial={false}>
          {state.game_running && state.current_game && (
            <motion.div
              initial={reduced ? { opacity: 0 } : { opacity: 0, y: -6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={reduced ? { opacity: 0 } : { opacity: 0, y: -6 }}
              transition={{ duration: reduced ? 0 : 0.22, ease: "easeOut" }}
              className="flex items-center justify-between gap-3 rounded-xl border border-accent-soft-border bg-accent-soft px-4 py-3"
            >
              <span className="min-w-0 truncate text-[13px] font-semibold text-text">
                Отслеживаются игры: {state.current_game}
              </span>
              <span className="flex shrink-0 items-center gap-[7px] text-[13px] font-semibold text-accent-text">
                <span className="h-[7px] w-[7px] rounded-full bg-accent-text" />
                запущена
              </span>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Состояние Telegram (FooterText) */}
        <Hint>
          {linked ? (
            <>
              Telegram: подключено — код {state.linked_code.trim()}. Уведомления о
              матчах будут приходить в Telegram.
            </>
          ) : (
            <>
              Telegram: не подключено. Откройте{" "}
              <Link onClick={() => void api.openBot()}>бота</Link>, отправьте ему любое
              сообщение и введите полученный код подключения в настройках.
            </>
          )}
        </Hint>

        {/* История событий: тихая строка с увеличенным хит-зоном ссылки
            (≥ 28 px по HIG accessibility); -mx-1 компенсирует вертикальный
            padding хит-зоны, чтобы группа оставалась выровненной по X. */}
        <button
          type="button"
          onClick={() => onTab("history")}
          className="-mx-1 w-fit cursor-pointer rounded-md px-1 py-2 text-[12px] leading-none text-accent-text outline-none hover:underline focus-visible:underline focus-visible:ring-2 focus-visible:ring-accent/60"
        >
          История событий
        </button>
      </div>
    </div>
  );
}
