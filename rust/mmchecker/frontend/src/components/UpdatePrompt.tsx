/// Оверлей «Доступно обновление» — порт draw_update_overlay / UpdatePromptWindow:
/// модалка-блокер (затемнение + блокировка кликов), панель 420 px, радиус 14,
/// hairline + тень; появление — spring scale+fade. Кнопки: Да (accent →
/// install_update), Нет (skip), «Больше не предлагать» (never).

import { AnimatePresence, motion, useReducedMotion } from "framer-motion";

import type { AppStateDto } from "../types";
import { api } from "../lib/api";
import { Button, Hint, SectionTitle } from "./ui";

export function UpdatePrompt({
  state,
  onState,
}: {
  state: AppStateDto;
  onState: (next: AppStateDto) => void;
}) {
  const reduced = useReducedMotion();
  const open = state.has_update && state.update_available !== null;
  // Установка: busy ставит install_update — оверлей не закрывается до
  // результата, «Да» показывает спиннер, остальные кнопки заблокированы.
  const installing = state.busy === "install_update";

  // «Вышла версия {tag} (сейчас установлена {maj}.{min}.{patch}). …» —
  // версия из state.version («v1.0.13» → «1.0.13»), тег без префикса v.
  const current = state.version.replace(/^v/i, "");
  const tag = state.update_available?.tag.replace(/^v/i, "") ?? "";
  const text =
    `Вышла версия ${tag} (сейчас установлена ${current}). ` +
    "Установить обновление? Приложение закроется, обновится и откроется заново.";

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          // absolute (не fixed): оверлей клипается скруглением корневого
          // контейнера — fixed жил бы вьюпортом и squares-ился по углам.
          className="absolute inset-0 z-50 flex items-center justify-center"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: reduced ? 0 : 0.18 }}
        >
          {/* Блокер: гасит клики по странице под панелью. Скрим мягче
              (HIG modality: затемнение намёком, панель — герой), blur
              держит читаемость фона. */}
          <div className="absolute inset-0 bg-black/40 backdrop-blur-[3px]" />

          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label="Доступно обновление"
            initial={reduced ? { opacity: 0 } : { opacity: 0, scale: 0.92, y: 10 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={reduced ? { opacity: 0 } : { opacity: 0, scale: 0.95, y: 6 }}
            transition={
              reduced
                ? { duration: 0 }
                : { type: "spring", stiffness: 380, damping: 30 }
            }
            className="relative w-[420px] max-w-[calc(100vw-40px)] rounded-2xl border border-hairline bg-surface p-6 shadow-pop"
          >
            <SectionTitle>Доступно обновление</SectionTitle>
            <p className="mt-2 text-[13px] leading-[19px] text-text-2">{text}</p>

            <div className="mt-6 flex items-center gap-2.5">
              <Button
                variant="accent"
                loading={installing}
                loadingLabel="Устанавливаю…"
                onClick={() => void api.installUpdate().then(onState)}
              >
                Да
              </Button>
              <Button
                disabled={installing}
                onClick={() => void api.dismissUpdate("skip").then(onState)}
              >
                Нет
              </Button>
              <Button
                disabled={installing}
                onClick={() => void api.dismissUpdate("never").then(onState)}
              >
                Больше не предлагать
              </Button>
            </div>

            {/* Ошибка установки видна прямо в оверлее: «Да» нажимаема заново. */}
            {state.install_error && (
              <Hint kind="error" className="mt-3">
                {state.install_error}
              </Hint>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
