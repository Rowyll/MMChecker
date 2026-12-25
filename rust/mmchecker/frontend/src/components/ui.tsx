/// UI-примитивы в духе macOS/HIG — порты стилей App.xaml (WPF) и widgets.rs
/// (egui): Button/IconButton/Toggle/Radio/Card/FieldLabel/Hint/SectionTitle/
/// CodeInput/Separator/ConnDot/Spinner/Link. Размеры — из эталона:
/// кнопка min-h 34, padding 20×8 (accent) / 14×8 (secondary), радиус 8;
/// трек 40×24, бегунок 20; radio-кольцо 20, точка 8 (целочисленная
/// центровка); поле mono 13, padding 12×8, радиус 8; card padding 18×14,
/// радиус 12; hint 11.5/17; label 11.

import { motion, useReducedMotion } from "framer-motion";
import { Loader2 } from "lucide-react";
import type { ButtonHTMLAttributes, ComponentProps, ReactNode } from "react";

import type { ResultKind } from "../types";

/** Склеивает классы (без зависимостей — просто filter+join). */
export function cn(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

// ---------- Спиннер ----------

export function Spinner({ size = 14 }: { size?: number }) {
  return <Loader2 size={size} className="animate-spin" aria-hidden />;
}

// ---------- Кнопки ----------

type ButtonVariant = "accent" | "secondary" | "ghost";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  /** Заменитель текста + спиннер; кнопка блокируется. */
  loading?: boolean;
  loadingLabel?: string;
}

const buttonBase =
  "inline-flex items-center justify-center gap-1.5 rounded-lg text-[13px] font-semibold " +
  "transition-colors duration-100 outline-none focus-visible:ring-2 focus-visible:ring-accent/60 " +
  "disabled:cursor-default";

const buttonVariants: Record<ButtonVariant, string> = {
  // AccentButton: filled accent, disabled — «выключенный» hover-фон + secondary-текст.
  accent:
    "bg-accent text-white hover:bg-accent-hover active:bg-accent-pressed " +
    "disabled:bg-hover disabled:text-text-2",
  // SecondaryButton/GhostButton: тихая поверхность + hairline-рамка.
  secondary:
    "bg-input text-text border border-input-border hover:bg-hover hover:border-input-border-hover " +
    "active:bg-hover-strong disabled:opacity-45",
  ghost:
    "bg-transparent text-text-2 hover:bg-hover hover:text-text active:bg-hover-strong " +
    "disabled:opacity-45",
};

export function Button({
  variant = "secondary",
  loading = false,
  loadingLabel,
  className,
  children,
  disabled,
  ...rest
}: ButtonProps) {
  const reduced = useReducedMotion();
  return (
    <motion.button
      whileTap={reduced || disabled || loading ? undefined : { scale: 0.97 }}
      className={cn(buttonBase, buttonVariants[variant], "min-h-[34px] px-4", className)}
      disabled={disabled || loading}
      {...(rest as ComponentProps<typeof motion.button>)}
    >
      {loading && <Spinner />}
      {loading && loadingLabel ? loadingLabel : children}
    </motion.button>
  );
}

/** Компактная кнопка-иконка 32×32 (TitleBar: шестерёнка, крестик…). */
export function IconButton({
  className,
  danger = false,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { danger?: boolean }) {
  return (
    <button
      className={cn(
        "flex h-8 w-8 items-center justify-center rounded-lg transition-colors duration-100",
        "text-text-2 outline-none focus-visible:ring-2 focus-visible:ring-accent/60",
        danger
          ? "hover:bg-close-hover-bg hover:text-close-hover-fg active:opacity-85"
          : "hover:bg-hover hover:text-text active:bg-hover-strong active:opacity-85",
        className,
      )}
      {...rest}
    />
  );
}

// ---------- Тумблер (FlatSwitch) ----------

interface ToggleProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  disabled?: boolean;
}

/** Тумблер Apple: трек 40×24, бегунок 20 (spring-slide), метка справа. */
export function Toggle({ checked, onChange, label, disabled }: ToggleProps) {
  const reduced = useReducedMotion();
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "group flex w-full cursor-pointer items-center gap-2.5 py-1 text-left outline-none",
        "focus-visible:ring-2 focus-visible:ring-accent/60 focus-visible:rounded-lg",
        disabled && "cursor-default opacity-40",
      )}
    >
      <span
        className={cn(
          "relative h-6 w-10 shrink-0 rounded-full transition-colors duration-150",
          checked
            ? "bg-accent group-hover:bg-accent-hover"
            : "bg-track-off group-hover:bg-track-off-hover",
        )}
      >
        <motion.span
          className="absolute top-0.5 left-0.5 h-5 w-5 rounded-full bg-white shadow-sm"
          animate={{ x: checked ? 16 : 0 }}
          initial={false}
          transition={
            reduced
              ? { duration: 0 }
              : { type: "spring", stiffness: 500, damping: 30 }
          }
        />
      </span>
      <span className="text-[13px] text-text">{label}</span>
    </button>
  );
}

// ---------- Радио (FlatRadio) ----------

interface RadioProps {
  checked: boolean;
  onSelect: () => void;
  label: string;
}

/** Радио-строка: кольцо 20 + точка в акценте, метка справа.
 *  Центровка точки: wrapper 20×20 без border + absolute inset-0 m-auto —
 *  точка считается от полного бордер-бокса кольца. Чётный размер точки
 *  (8 px) даёт целочисленные края (6..14 в 20-px кольце): прежние 9 px в
 *  17-px content-box (нечётный из-за border 1.5 px) давали полупиксельный
 *  сдвиг и мыло на краях. */
export function Radio({ checked, onSelect, label }: RadioProps) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={checked}
      onClick={onSelect}
      className="group flex w-full cursor-pointer items-center gap-2.5 py-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-accent/60 focus-visible:rounded-lg"
    >
      <span className="relative h-5 w-5 shrink-0">
        <span
          className={cn(
            "absolute inset-0 rounded-full border-[1.5px] transition-colors duration-100",
            checked
              ? "border-accent group-hover:border-accent-hover"
              : "border-radio-ring group-hover:border-radio-ring-hover",
          )}
        />
        {checked && (
          <motion.span
            initial={{ scale: 0.4, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            className="absolute inset-0 m-auto h-2 w-2 rounded-full bg-accent"
          />
        )}
      </span>
      <span className="text-[13px] text-text">{label}</span>
    </button>
  );
}

// ---------- Карточка / заголовки / подсказки ----------

/** Карточка «поднятой» поверхности: фон + hairline + тень + радиус 12,
 *  padding 18×14. Тень (tokens shadow-card) удерживает карточку отделённой
 *  от матового Mica в обеих темах — hairline один слаб для светлой. */
export function Card({
  className,
  children,
  onClick,
  title,
}: {
  className?: string;
  children: ReactNode;
  onClick?: () => void;
  title?: string;
}) {
  const interactive = Boolean(onClick);
  return (
    <div
      title={title}
      onClick={onClick}
      className={cn(
        "rounded-2xl border border-hairline bg-surface/80 p-[14px_18px] shadow-card backdrop-blur-xl",
        interactive &&
          "cursor-pointer transition-colors duration-150 hover:bg-surface/95",
        className,
      )}
    >
      {children}
    </div>
  );
}

/** Подпись поля/секции: 11, semibold, tertiary (TELEGRAM, Номер подключения…). */
export function FieldLabel({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("text-[11px] font-semibold tracking-wide text-text-3", className)}>
      {children}
    </div>
  );
}

/** Заголовок секции/панели: 16 semibold (SectionTitle). */
export function SectionTitle({ children }: { children: ReactNode }) {
  return <div className="text-base font-semibold text-text">{children}</div>;
}

/** Цвет подсказки по семантике результата (порт hint_colored). */
export function hintClass(kind: ResultKind | "idle"): string {
  switch (kind) {
    case "success":
      return "text-success";
    case "error":
      return "text-error";
    default:
      return "text-text-2";
  }
}

/** Подсказка: 11.5, leading 17, secondary, перенос; цвет — по kind. */
export function Hint({
  children,
  kind = "secondary",
  className,
}: {
  children: ReactNode;
  kind?: ResultKind;
  className?: string;
}) {
  return (
    <p className={cn("text-[11.5px] leading-[17px] text-wrap", hintClass(kind), className)}>
      {children}
    </p>
  );
}

/** Ссылка в подсказке: accent-text, подчёркивание только на hover. */
export function Link({
  children,
  onClick,
}: {
  children: ReactNode;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="cursor-pointer text-accent-text outline-none hover:underline focus-visible:underline"
    >
      {children}
    </button>
  );
}

// ---------- Поле кода / разделитель / точка ----------

/** Моноширинное поле кода подключения (InputTextBox: mono 13, padding 12×8). */
export function CodeInput({
  value,
  onChange,
  disabled,
  width = 180,
}: {
  value: string;
  onChange: (next: string) => void;
  disabled?: boolean;
  width?: number;
}) {
  return (
    <input
      value={value}
      disabled={disabled}
      maxLength={12}
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => onChange(e.target.value.toUpperCase())}
      style={{ width }}
      className={cn(
        "rounded-lg border border-input-border bg-input px-3 py-2 font-mono text-[13px] text-text",
        "caret-accent outline-none transition-colors duration-100",
        "hover:border-input-border-hover focus:border-accent",
        "disabled:opacity-50",
      )}
    />
  );
}

/** Hairline-разделитель 1 px. */
export function Separator({ className }: { className?: string }) {
  return <div className={cn("h-px w-full bg-hairline", className)} />;
}

/** Точка состояния подключения: success — привязан, idle — нет (ConnDot 8 px). */
export function ConnDot({ connected }: { connected: boolean }) {
  return (
    <span
      className={cn(
        "h-2 w-2 shrink-0 rounded-full transition-colors duration-200",
        connected ? "bg-success" : "bg-idle",
      )}
    />
  );
}
