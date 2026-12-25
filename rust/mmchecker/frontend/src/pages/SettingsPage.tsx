/// Страница «Настройки» — порт draw_settings_page / SettingsPage:
/// секции-карточки TELEGRAM / ПОВЕДЕНИЕ / ВНЕШНИЙ ВИД / ОБНОВЛЕНИЯ / ДАННЫЕ.
/// Все изменения уходят командами (set_setting / connect / …), ответ —
/// полный снимок состояния (optimistic не нужен: бэкенд — источник правды).

import {
  Button,
  Card,
  CodeInput,
  ConnDot,
  FieldLabel,
  Hint,
  Link,
  Radio,
  Separator,
  Toggle,
} from "../components/ui";
import { api } from "../lib/api";
import { useTheme } from "../lib/theme";
import type { AppStateDto } from "../types";

export function SettingsPage({
  state,
  onState,
  connectCode,
  onConnectCode,
}: {
  state: AppStateDto;
  onState: (next: AppStateDto) => void;
  /** Ввод кода хранит App: переключение вкладок размонтирует страницу. */
  connectCode: string;
  onConnectCode: (next: string) => void;
}) {
  const theme = useTheme();
  const connected = state.linked_code.trim().length > 0;

  const patch = (p: Record<string, unknown>) =>
    void api.setSetting(p).then(onState);

  // ----- TELEGRAM -----
  const onConnect = () => {
    if (connected) {
      void api.disconnect().then(onState);
    } else {
      void api.connect(connectCode).then(onState);
    }
  };

  return (
    <div className="flex flex-col gap-[18px]">
      {/* ===== TELEGRAM ===== */}
      <section>
        <FieldLabel className="mb-2">TELEGRAM</FieldLabel>
        <Card className="flex flex-col">
          {/* Статус подключения + тестовое уведомление */}
          <div className="flex items-center justify-between gap-3">
            <div className="flex min-w-0 items-center gap-2">
              <ConnDot connected={connected} />
              <span className="truncate text-[13px] text-text">
                {connected
                  ? "Подключено"
                  : (state.connection_note ?? "Не подключено")}
              </span>
            </div>
            <Button
              loading={state.busy === "test"}
              loadingLabel="Проверяю…"
              disabled={state.busy === "connect" || state.busy === "test"}
              onClick={() => void api.sendTest().then(onState)}
            >
              Проверить уведомление
            </Button>
          </div>

          <Separator className="my-3" />

          {/* Номер подключения. При «Подключено» поле заблокировано и показывает
              активный код (WPF держит поле пустым/с введённым текстом — здесь
              LinkedCode информативнее и не ломает тексты страницы). */}
          <FieldLabel className="mb-1.5">Номер подключения</FieldLabel>
          <div className="flex items-center justify-between gap-3">
            <CodeInput
              value={connected ? state.linked_code.trim() : connectCode}
              onChange={onConnectCode}
              disabled={connected}
            />
            <Button
              variant={connected ? "secondary" : "accent"}
              disabled={state.busy === "connect"}
              loading={state.busy === "connect"}
              loadingLabel="Подключаю…"
              onClick={onConnect}
            >
              {connected ? "Отключить" : "Подключить"}
            </Button>
          </div>

          {/* Подсказка про бота */}
          <Hint className="mt-3">
            Чтобы получить номер, откройте{" "}
            <Link onClick={() => void api.openBot()}>@mmchecking_bot</Link> в Telegram
            и отправьте ему любое сообщение — бот пришлёт ваш уникальный номер
            подключения.
          </Hint>

          {/* Результат последней операции */}
          {state.result_text && (
            <Hint kind={state.result_kind} className="mt-2">
              {state.result_text}
            </Hint>
          )}
        </Card>
      </section>

      {/* ===== ПОВЕДЕНИЕ ===== */}
      <section>
        <FieldLabel className="mb-2">ПОВЕДЕНИЕ</FieldLabel>
        <Card className="flex flex-col">
          <Toggle
            checked={state.autostart_enabled}
            onChange={(v) => patch({ autostart_enabled: v })}
            label="Автозапуск при входе в Windows"
          />

          <div className="mt-2.5">
            <Toggle
              checked={state.start_in_background}
              onChange={(v) => patch({ start_in_background: v })}
              label="Запускать в фон — без окна, сразу в трей"
            />
            <Hint className="mt-1.5">
              Работает вместе с автозапуском: программа тихо стартует в трее, окно
              откроется двойным кликом по значку.
            </Hint>
          </div>

          <Separator className="my-3" />

          {/* Поведение кнопки закрытия */}
          <div className="flex flex-col gap-1" role="radiogroup" aria-label="При закрытии окна">
            <Radio
              checked={state.minimize_to_tray}
              onSelect={() => patch({ minimize_to_tray: true })}
              label="Программа остаётся в трее"
            />
            <Radio
              checked={!state.minimize_to_tray}
              onSelect={() => patch({ minimize_to_tray: false })}
              label="Программа закрывается полностью"
            />
          </div>

          <Separator className="my-3" />

          <Toggle
            checked={state.auto_pause_during_game}
            onChange={(v) => patch({ auto_pause_during_game: v })}
            label="Не отправлять уведомление, если окно игры в фокусе"
          />
          <Hint className="mt-1.5">
            Полезно, если вы обычно сидите в игре во время поиска матча — мигание на
            панели задач и так заметно.
          </Hint>
        </Card>
      </section>

      {/* ===== ВНЕШНИЙ ВИД ===== */}
      <section>
        <FieldLabel className="mb-2">ВНЕШНИЙ ВИД</FieldLabel>
        <Card className="flex flex-col">
          <div
            className="flex flex-col gap-1"
            role="radiogroup"
            aria-label="Тема интерфейса"
          >
            <Radio
              checked={theme.mode === "system"}
              onSelect={() => theme.setMode("system")}
              label="Как в системе"
            />
            <Radio
              checked={theme.mode === "light"}
              onSelect={() => theme.setMode("light")}
              label="Светлая"
            />
            <Radio
              checked={theme.mode === "dark"}
              onSelect={() => theme.setMode("dark")}
              label="Тёмная"
            />
          </div>
          <Hint className="mt-2.5">
            Тема интерфейса и подсветки окна. «Как в системе» следует настройке Windows;
            выбор запоминается.
          </Hint>
        </Card>
      </section>

      {/* ===== ОБНОВЛЕНИЯ ===== */}
      <section>
        <FieldLabel className="mb-2">ОБНОВЛЕНИЯ</FieldLabel>
        <Card>
          <div className="flex items-center gap-3">
            <div className="flex shrink-0 items-center gap-2">
              <Button
                loading={state.busy === "check_updates"}
                loadingLabel="Проверяю…"
                disabled={state.busy === "check_updates"}
                onClick={() => void api.checkUpdates(true).then(onState)}
              >
                Проверить обновления
              </Button>
              <Button onClick={() => void api.openGithub()}>GitHub</Button>
            </div>
            {state.update_status && (
              <Hint kind={state.update_kind} className="min-w-0">
                {state.update_status}
              </Hint>
            )}
          </div>
        </Card>
      </section>

      {/* ===== ДАННЫЕ ===== */}
      <section>
        <FieldLabel className="mb-2">ДАННЫЕ</FieldLabel>
        <Card>
          <div className="flex items-center gap-3">
            <Button
              className="shrink-0"
              onClick={() => void api.openDataFolder()}
            >
              Открыть папку данных
            </Button>
            <Hint>
              settings.json, games.json, история событий и debug.log в
              %APPDATA%\MMChecker.
            </Hint>
          </div>
        </Card>
      </section>
    </div>
  );
}