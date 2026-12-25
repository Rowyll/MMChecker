/// Кнопки оконного меню для окна без рамок (decorations:false):
/// свернуть / закрыть — порт WindowCloseButton + IconButton (WPF).
/// Maximize нет намеренно: окно не разворачивается на весь экран
/// (maximizable:false в конфиге, SC_MAXIMIZE глушит chrome.rs);
/// раскладку сохраняем — close крайняя справа, minimize слева от неё.

import { Minus, X } from "lucide-react";

import { api } from "../lib/api";
import { IconButton } from "./ui";

export function WindowControls() {
  const win = api.window;
  return (
    <div className="flex items-center gap-1">
      <IconButton title="Свернуть" onClick={() => void win.minimize()}>
        <Minus size={15} strokeWidth={1.8} />
      </IconButton>
      <IconButton danger title="Закрыть" onClick={() => void win.close()}>
        <X size={14} strokeWidth={1.8} />
      </IconButton>
    </div>
  );
}