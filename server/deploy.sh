#!/usr/bin/env bash
# Развёртывание центрального сервера Local Game Notifier в Cloudflare Workers.
#
# Запуск:  bash server/deploy.sh
# При первом запуске попросит авторизоваться в Cloudflare (откроется браузер).
#
# Секреты (BOT_TOKEN, WEBHOOK_SECRET, APP_SECRET) хранятся в server/secrets.env
# (файл НЕ отслеживается git) и выставляются как зашифрованные секреты Worker'а
# через `wrangler secret put`. Если файла нет или в нём не хватает значений —
# недостающие генерируются автоматически.
set -euo pipefail
cd "$(dirname "$0")"

TOML="wrangler.toml"
SECRETS_FILE="secrets.env"

gen_hex() { head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n'; }

touch "$SECRETS_FILE"

# get_or_generate ИМЯ — читает значение из secrets.env; если пусто — генерирует.
get_or_generate() {
  local name="$1" value
  value="$(grep -E "^${name}=" "$SECRETS_FILE" | head -1 | cut -d= -f2- || true)"
  if [ -z "$value" ]; then
    value="$(gen_hex)"
    echo "${name}=${value}" >> "$SECRETS_FILE"
    echo "Сгенерирован новый секрет: $name (сохранён в server/secrets.env)"
  fi
  printf '%s' "$value"
}

echo "==> Секреты..."
BOT_TOKEN="$(get_or_generate BOT_TOKEN)"
WEBHOOK_SECRET="$(get_or_generate WEBHOOK_SECRET)"
APP_SECRET="$(get_or_generate APP_SECRET)"

echo "==> Проверка авторизации Cloudflare..."
if npx --yes wrangler whoami 2>&1 | grep -qi "not authenticated"; then
  echo "Требуется однократная авторизация — откроется браузер."
  echo "Если аккаунта Cloudflare ещё нет — зарегистрируйтесь в открывшемся окне (это бесплатно)."
  npx --yes wrangler login
fi

echo "==> Пространство KV (связка код -> chat_id)..."
KV_ID="$(grep -E '^id = ' "$TOML" | head -1 | sed -E 's/^id *= *"([a-f0-9]+)".*/\1/')"
if [ -z "$KV_ID" ] || [ "$KV_ID" = "PLACEHOLDER_KV_ID" ]; then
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

echo "==> Установка секретов в Worker..."
printf '%s' "$BOT_TOKEN"     | npx --yes wrangler secret put BOT_TOKEN
printf '%s' "$WEBHOOK_SECRET" | npx --yes wrangler secret put WEBHOOK_SECRET
printf '%s' "$APP_SECRET"    | npx --yes wrangler secret put APP_SECRET

echo "==> Настройка вебхука Telegram..."
HOOK_OUT="$(curl -s "https://api.telegram.org/bot${BOT_TOKEN}/setWebhook?url=${WORKER_URL}/webhook&secret_token=${WEBHOOK_SECRET}")"
echo "$HOOK_OUT"

echo ""
echo "==> Готово!"
echo "URL сервера: $WORKER_URL"
echo "Этот URL должен совпадать с ServerConfig.DefaultUrl в приложении (src/MMChecker/ServerConfig.cs),"
echo "а APP_SECRET из server/secrets.env — с ServerConfig.AppSecret. После их смены пересоберите приложение."
