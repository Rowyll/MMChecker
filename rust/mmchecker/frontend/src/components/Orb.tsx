/// Орб статуса — порт widgets::draw_orb / StatusButtonHost (WPF): свечение +
/// дышащая pulse-волна (2.8 с, scale 1→1.16, opacity 0.32→0) + тонированный
/// диск (16% цвета) + кольцо 2.5 px + глиф. Базовый размер 64×64; параметр
/// size масштабирует все слои пропорционально (страница статуса использует
/// 108 px — hero-присутствие в компактном окне). Клик = кнопка статуса.
///
/// Состояние (ортб_state, WPF UpdateStatusButton):
///   не привязан              → warning, «!» (Бот не настроен)
///   привязан + нет связи     → warning, «!» (нажмите, чтобы проверить связь)
///   привязан + трекинг вкл   → error, стоп («нажмите, чтобы остановить»)
///   привязан + трекинг выкл  → success, пуск («нажмите, чтобы включить»)

import { motion, useReducedMotion } from "framer-motion";
import { CircleAlert } from "lucide-react";

export type OrbGlyphKind = "warning" | "play" | "stop";

export interface OrbState {
  color: "warning" | "error" | "success";
  glyph: OrbGlyphKind;
  tooltip: string;
}

/** Чистая функция состояния орба — порт orb_state(). */
export function orbState(
  linked: boolean,
  tracking: boolean,
  connectionLost: boolean,
): OrbState {
  if (!linked) {
    return { color: "warning", glyph: "warning", tooltip: "Бот не настроен" };
  }
  if (connectionLost) {
    return {
      color: "warning",
      glyph: "warning",
      tooltip: "Нет соединения — нажмите, чтобы проверить связь",
    };
  }
  if (tracking) {
    return {
      color: "error",
      glyph: "stop",
      tooltip: "Отслеживание активно — нажмите, чтобы остановить",
    };
  }
  return {
    color: "success",
    glyph: "play",
    tooltip: "Нажмите, чтобы включить отслеживание",
  };
}

const COLOR_VAR: Record<OrbState["color"], string> = {
  warning: "var(--app-warning)",
  error: "var(--app-error)",
  success: "var(--app-success)",
};

/**
 * Глифы ~40% диаметра тонированного диска с равным оптическим весом:
 * CircleAlert (круг r=10/24 viewBox), а пуск и стоп — собственные фигуры
 * точного размера (у Lucide Square/Play форма занимает лишь ~75% viewBox
 * и выглядела теряющейся). Все размеры — от scale-фактора s = size/64,
 * чтобы пропорции WPF-эталона держались на любом размере орба.
 */
function Glyph({ glyph, color, s }: { glyph: OrbGlyphKind; color: string; s: number }) {
  if (glyph === "warning") {
    return <CircleAlert size={Math.round(26 * s)} strokeWidth={2.2} style={{ color }} aria-hidden />;
  }
  if (glyph === "play") {
    // Пуск: залитый треугольник 19×22, сдвиг +2 px вправо (оптический центр).
    return (
      <span
        aria-hidden
        style={{
          width: Math.round(19 * s),
          height: Math.round(22 * s),
          marginLeft: Math.round(2 * s),
          background: color,
          clipPath: "polygon(0 0, 100% 50%, 0 100%)",
        }}
      />
    );
  }
  // Стоп: залитый квадрат 22×22, радиус 5.
  return (
    <span
      aria-hidden
      style={{
        width: Math.round(22 * s),
        height: Math.round(22 * s),
        borderRadius: Math.round(5 * s),
        background: color,
      }}
    />
  );
}

export function Orb({
  state,
  onClick,
  size = 64,
}: {
  state: OrbState;
  onClick: () => void;
  /** Диаметр орба в px (базовый WPF-эталон — 64). */
  size?: number;
}) {
  const reduced = useReducedMotion();
  const color = COLOR_VAR[state.color];
  const s = size / 64;

  return (
    <motion.button
      type="button"
      title={state.tooltip}
      onClick={(e) => {
        // Карточка статуса тоже кликабельна — гасим всплытие, иначе
        // on_status_button сработает дважды (переключение отменится).
        e.stopPropagation();
        onClick();
      }}
      whileTap={reduced ? undefined : { scale: 0.92 }}
      style={{ width: size, height: size }}
      className="relative shrink-0 cursor-pointer rounded-full outline-none focus-visible:ring-2 focus-visible:ring-accent/60"
      aria-label={state.tooltip}
    >
      {/* Свечение: тихий ореол вместо кричащего — цвет работает на статус,
          а не на декор (HIG color › Liquid Glass color: «apply color
          sparingly»). */}
      <span
        aria-hidden
        className="absolute rounded-full"
        style={{
          inset: `${-6 * s}px`,
          background: color,
          opacity: 0.18,
          filter: `blur(${Math.round(16 * s)}px)`,
          transform: "scale(1.02)",
        }}
      />
      {/* Дышащая pulse-волна: 2.8 с, scale 1→1.16, opacity 0.32→0 —
          медленный «выдох», а не тревожный маяк. */}
      {!reduced && (
        <motion.span
          aria-hidden
          className="absolute inset-0 rounded-full border-[1.5px]"
          style={{ borderColor: color }}
          animate={{ scale: [1, 1.16], opacity: [0.32, 0] }}
          transition={{
            duration: 2.8,
            repeat: Infinity,
            ease: "easeOut",
            times: [0, 1],
          }}
        />
      )}
      {/* Тонированный диск: 16% цвета кольца. */}
      <span
        aria-hidden
        className="absolute rounded-full"
        style={{ inset: `${5 * s}px`, background: color, opacity: 0.16 }}
      />
      {/* Цветное кольцо 2.5 px (масштабируется с орбом). */}
      <span
        aria-hidden
        className="absolute inset-0 rounded-full"
        style={{ borderColor: color, borderWidth: 2.5 * s }}
      />
      {/* Глиф — того же цвета. */}
      <span className="absolute inset-0 flex items-center justify-center">
        <Glyph glyph={state.glyph} color={color} s={s} />
      </span>
    </motion.button>
  );
}
