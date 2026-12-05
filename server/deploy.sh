#!/usr/bin/env bash
# Развёртывание центрального сервера Local Game Notifier в Cloudflare Workers.
#
# Запуск:  bash server/deploy.sh
# При первом запуске попросит авторизоваться в Cloudflare (откроется браузер).
set -euo pipefail
cd "$(dirname "$0")"

TOML="wrangler.toml"

read_secret() {
  # read_secret ИМЯ_ПЕРЕМЕННОЙ — достаёт значение из wrangler.toml.
  grep -E "^$1" "$TOML" | head -1 | sed -E 's/^[A-Z_]+ *= *"(.*)".*/\1/'
}

echo "==> Проверка авторизации Cloudflare..."
if npx --yes wrangler whoami 2>&1 | grep -qi "not authenticated"; then
  echo "Требуется однократная авторизация — откроется браузер."
  echo "Если аккаунта Cloudflare ещё нет — зарегистрируйтесь в открывшемся окне (это бесплатно)."
  npx --yes wrangler login
fi

APP_SECRET="$(read_secret APP_SECRET)"
WEBHOOK_SECRET="$(read_secret WEBHOOK_SECRET)"
BOT_TOKEN="$(read_secret BOT_TOKEN)"

echo "==> Пространство KV (связка код -> chat_id)..."
KV_ID="$(grep -E '^id = ' "$TOML" | head -1 | sed -E 's/^id *= *"(.*)".*/\1/')"
if [ "$KV_ID" = "PLACEHOLDER_KV_ID" ]; then
  CREATE_OUT="$(npx --yes wrangler kv namespace create LINKS 2>&1)"
  echo "$CREATE_OUT"
  KV_ID="$(echo "$CREATE_OUT" | grep -oE 'id = "[a-f0-9]+"' | head -1 | sed -E 's/id = "([a-f0-9]+)"/\1/')"
  if [ -z "$KV_ID" ]; then
    echo "Не удалось получить ID пространства KV." >&2
    exit 1
  fi
  sed -i.bak "s/PLACEHOLDER_KV_ID/$KV_ID/" "$TOML" && rm -f "${TOML}.bak"
  echo "KV namespace: $KV_ID"
else
  echo "Уже настроен: $KV_ID"
fi

echo "==> Публикация Worker..."
DEPLOY_OUT="$(npx --yes wrangler deploy 2>&1)"
echo "$DEPLOY_OUT"
WORKER_URL="$(echo "$DEPLOY_OUT" | grep -oE 'https://[a-zA-Z0-9.-]+workers\.dev' | head -1)"
if [ -z "$WORKER_URL" ]; then
  echo "Не удалось определить URL Worker — посмотрите вывод выше." >&2
  exit 1
fi
echo "Worker: $WORKER_URL"

echo "==> Настройка вебхука Telegram..."
HOOK_OUT="$(curl -s "https://api.telegram.org/bot${BOT_TOKEN}/setWebhook?url=${WORKER_URL}/webhook&secret_token=${WEBHOOK_SECRET}")"
echo "$HOOK_OUT"

echo ""
echo "==> Готово!"
echo "URL сервера: $WORKER_URL"
echo "Этот URL должен совпадать с ServerConfig.DefaultUrl в приложении (src/LocalGameNotifier/ServerConfig.cs)."