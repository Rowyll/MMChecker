/**
 * MMChecker — центральный сервер (Cloudflare Worker).
 *
 * Эндпоинты:
 *   POST /webhook          — вебхук Telegram Bot API (выдаёт коды подключения).
 *   GET  /status?code=N    — проверка кода приложением (заголовок X-App-Secret).
 *   POST /notify           — отправка уведомления пользователю по коду (заголовок X-App-Secret).
 *
 * Хранение: Cloudflare KV, ключи "code:<номер>" -> chat_id и "chat:<chat_id>" -> номер.
 */

const BOT_API = (token, method) => `https://api.telegram.org/bot${token}/${method}`;

async function tgCall(token, method, payload) {
  const res = await fetch(BOT_API(token, method), {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  return res.json();
}

function json(data, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { 'Content-Type': 'application/json; charset=utf-8' },
  });
}

// Сравнение строк за постоянное время: полный проход всегда по максимальной
// длине, время не зависит ни от длины, ни от содержимого строк.
function safeEqual(a, b) {
  if (typeof a !== 'string' || typeof b !== 'string') return false;
  const bufA = new TextEncoder().encode(a);
  const bufB = new TextEncoder().encode(b);
  let diff = bufA.length === bufB.length ? 0 : 1;
  const len = Math.max(bufA.length, bufB.length);
  for (let i = 0; i < len; i++) {
    diff |= (i < bufA.length ? bufA[i] : 0) ^ (i < bufB.length ? bufB[i] : 0);
  }
  return diff === 0;
}

function checkAppSecret(request, env) {
  return safeEqual(request.headers.get('X-App-Secret'), env.APP_SECRET);
}

// Rate limiter на инстанс (best-effort между изолятами Cloudflare: счётчики
// не суммируются, поэтому он лишь сдерживает один источник, а не защищает от
// распределённого перебора). Основная защита от перебора — большая энтропия
// кода подключения (12 символов ≈ 60 бит) и одинаковые ответы для чужих кодов.
function makeRateLimiter(maxPerMinute) {
  const hits = new Map(); // key -> { count, resetAt }
  return function rateLimited(key) {
    const now = Date.now();
    let entry = hits.get(key);
    if (!entry || now >= entry.resetAt) {
      entry = { count: 0, resetAt: now + 60_000 };
      hits.set(key, entry);
      if (hits.size > 10_000) {
        for (const [k, v] of hits) if (now >= v.resetAt) hits.delete(k);
      }
    }
    entry.count++;
    return entry.count > maxPerMinute;
  };
}

const ipStatusLimiter = makeRateLimiter(60);   // /status: 60 запросов/мин на IP
const ipNotifyLimiter = makeRateLimiter(20);   // /notify: 20 запросов/мин на IP
const chatNotifyLimiter = makeRateLimiter(30); // /notify: 30 уведомлений/мин на один чат

function clientIp(request) {
  return request.headers.get('CF-Connecting-IP') || 'unknown';
}

// Алфавит новых кодов: заглавные латинские буквы без неоднозначных I/L/O и
// цифры без 0/1 (31 символ). Код из 12 символов даёт ~60 бит энтропии —
// 31^12 ≈ 10^18 комбинаций, перебор практически невозможен.
const CODE_ALPHABET = 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';
const NEW_CODE_LENGTH = 12;
const LEGACY_CODE_RE = /^[A-Z0-9]{6}$/; // старые коды (6 символов) — поддерживаем

function randomCode() {
  // Равномерный код из NEW_CODE_LENGTH символов алфавита.
  // Отбрасываем значения >= 248 (31*8), чтобы модуло не смещало распределение.
  const bytes = new Uint8Array(1);
  let code = '';
  while (code.length < NEW_CODE_LENGTH) {
    crypto.getRandomValues(bytes);
    if (bytes[0] >= CODE_ALPHABET.length * 8) continue; // rejection sampling
    code += CODE_ALPHABET[bytes[0] % CODE_ALPHABET.length];
  }
  return code;
}

// Валидный код подключения: старый формат (6 символов [A-Z0-9]) или новый (12 символов).
function isValidCode(code) {
  if (typeof code !== 'string') return false;
  if (LEGACY_CODE_RE.test(code)) return true;
  if (code.length !== NEW_CODE_LENGTH) return false;
  for (const ch of code) {
    if (!CODE_ALPHABET.includes(ch)) return false;
  }
  return true;
}

async function ensureCode(env, chatId) {
  const existing = await env.LINKS.get(`chat:${chatId}`);
  if (existing) return { code: existing, isNew: false };

  // Генерием уникальный номер (коллизия крайне маловероятна, но проверим).
  let code;
  for (let attempt = 0; attempt < 20; attempt++) {
    code = randomCode();
    const taken = await env.LINKS.get(`code:${code}`);
    if (!taken) break;
  }

  await env.LINKS.put(`code:${code}`, String(chatId));
  await env.LINKS.put(`chat:${chatId}`, code);
  return { code, isNew: true };
}

async function removeLink(env, chatId) {
  const code = await env.LINKS.get(`chat:${chatId}`);
  if (code) {
    await env.LINKS.delete(`chat:${chatId}`);
    await env.LINKS.delete(`code:${code}`);
  }
  return code;
}

async function handleWebhook(request, env, ctx) {
  // Telegram присылает секрет в заголовке X-Telegram-Bot-Api-Secret-Token.
  if (!safeEqual(request.headers.get('X-Telegram-Bot-Api-Secret-Token'), env.WEBHOOK_SECRET)) {
    return new Response('Forbidden', { status: 403 });
  }

  let update;
  try {
    update = await request.json();
  } catch {
    return new Response('Bad Request', { status: 400 });
  }

  const message = update.message || update.edited_message;
  if (message && message.chat) {
    ctx.waitUntil(processMessage(message, env));
  }

  const cq = update.callback_query;
  if (cq && cq.message && cq.message.chat) {
    ctx.waitUntil(processCallbackQuery(cq, env));
  }

  // Всегда 200 — иначе Telegram будет ретраить.
  return new Response('OK');
}

// ── Панель управления: одно постоянное сообщение с инлайн-кнопками ─────────────
// Его message_id хранится в KV (ctrl:<chat_id>) и редактируется на месте,
// поэтому блок всегда один и не засоряет чат.

function controlPayload(chatId, connected, code) {
  const text = connected
    ? '<b>🔔 MMChecker</b>\n\n' +
      '✅ <b>Подключено</b>\n' +
      `Ваш код подключения: <code>${code}</code>\n\n` +
      'Введите этот код в приложении (Настройки → Номер подключения).\n' +
      'Уведомления о найденных матчах приходят отдельными сообщениями и исчезают через минуту.'
    : '<b>🔔 MMChecker</b>\n\n' +
      '⛔️ <b>Не подключено</b>\n' +
      'Нажмите кнопку ниже, чтобы получить код подключения для приложения.';
  const keyboard = connected
    ? { inline_keyboard: [[{ text: '🔗 Отвязать', callback_data: 'unlink' }]] }
    : { inline_keyboard: [[{ text: '🔑 Получить код', callback_data: 'get_code' }]] };
  return { chat_id: Number(chatId), text, parse_mode: 'HTML', reply_markup: keyboard };
}

async function sendOrEditControl(env, chatId) {
  const code = await env.LINKS.get(`chat:${chatId}`);
  const payload = controlPayload(chatId, !!code, code || '');

  const ctrlId = await env.LINKS.get(`ctrl:${chatId}`);
  if (ctrlId) {
    const res = await tgCall(env.BOT_TOKEN, 'editMessageText', {
      chat_id: payload.chat_id,
      message_id: Number(ctrlId),
      text: payload.text,
      parse_mode: payload.parse_mode,
      reply_markup: payload.reply_markup,
    });
    if (res.ok) return;
    // Редактирование не удалось (сообщение удалено пользователем или старше 48 ч)
    // — отправим новый блок и заменим его id.
    await env.LINKS.delete(`ctrl:${chatId}`);
  }

  const res = await tgCall(env.BOT_TOKEN, 'sendMessage', payload);
  if (res.ok && res.result && res.result.message_id) {
    await env.LINKS.put(`ctrl:${chatId}`, String(res.result.message_id));
  }
}

async function processCallbackQuery(cq, env) {
  const chat = cq.message.chat;
  if (chat.type !== 'private') return;
  const chatId = chat.id;

  // Снимаем «крутилку» с кнопки.
  tgCall(env.BOT_TOKEN, 'answerCallbackQuery', { callback_query_id: cq.id }).catch(() => {});

  if (cq.data === 'unlink') {
    await removeLink(env, chatId);
  } else if (cq.data === 'get_code') {
    await ensureCode(env, chatId);
  }
  await sendOrEditControl(env, chatId);
}

async function processMessage(message, env) {
  const chat = message.chat;
  // Отвечаем только в личных чатах.
  if (chat.type !== 'private') return;

  const chatId = chat.id;
  const text = (message.text || '').trim();
  const lower = text.toLowerCase();

  if (lower === '/unlink' || lower === '/stop' || lower === '/отключить') {
    await removeLink(env, chatId);
    await sendOrEditControl(env, chatId);
    return;
  }

  // Любое сообщение — выдаём код при необходимости и показываем панель управления.
  await ensureCode(env, chatId);
  await sendOrEditControl(env, chatId);
}

async function handleStatus(request, url, env) {
  if (ipStatusLimiter(clientIp(request))) return json({ ok: false, error: 'rate_limited' }, 429);
  if (!checkAppSecret(request, env)) return json({ ok: false, error: 'forbidden' }, 403);

  const code = (url.searchParams.get('code') || '').trim().toUpperCase();
  if (!isValidCode(code)) return json({ ok: false, linked: false, error: 'bad_code' }, 400);

  const chatId = await env.LINKS.get(`code:${code}`);
  return json({ ok: true, linked: !!chatId });
}

// ── Автоудаление уведомлений о матчах через минуту ─────────────────────────
// Основной механизм — таймер в ctx.waitUntil (ровно через 60 с).
// Страховка — запись в KV с expirationTtl + cron-обработчик: если изолят
// Cloudflare успеет «уснуть» раньше, уведомление удалит ближайшая минута cron'а.
const NOTIFICATION_TTL_MS = 60_000;

async function scheduleNotificationDeletion(env, chatId, messageId) {
  const key = `notif:${chatId}:${messageId}`;
  try {
    await env.LINKS.put(key, String(Date.now() + NOTIFICATION_TTL_MS), { expirationTtl: 3600 });
  } catch { /* KV недоступен — по полагаемся на таймер */ }

  await new Promise((resolve) => setTimeout(resolve, NOTIFICATION_TTL_MS));

  try {
    await tgCall(env.BOT_TOKEN, 'deleteMessage', { chat_id: Number(chatId), message_id: messageId });
  } catch { /* уже удалено — не страшно */ }
  try {
    await env.LINKS.delete(key);
  } catch { /* ttl сам сотрёт */ }
}

async function cleanupExpiredNotifications(env) {
  const now = Date.now();
  let cursor;
  do {
    const listing = await env.LINKS.list({ prefix: 'notif:', cursor, limit: 1000 });
    for (const key of listing.keys) {
      let expiry = 0;
      try { expiry = Number(await env.LINKS.get(key.name)) || 0; } catch { continue; }
      if (expiry && expiry <= now) {
        const parts = key.name.split(':');
        const chatId = parts[1];
        const messageId = parts.slice(2).join(':');
        try {
          await tgCall(env.BOT_TOKEN, 'deleteMessage', { chat_id: Number(chatId), message_id: Number(messageId) });
        } catch { /* уже удалено */ }
        try { await env.LINKS.delete(key.name); } catch { /* ignore */ }
      }
    }
    cursor = listing.list_complete ? undefined : listing.cursor;
  } while (cursor);
}

async function handleNotify(request, env, ctx) {
  if (ipNotifyLimiter(clientIp(request))) return json({ ok: false, error: 'rate_limited' }, 429);
  if (!checkAppSecret(request, env)) return json({ ok: false, error: 'forbidden' }, 403);

  let body;
  try {
    body = await request.json();
  } catch {
    return json({ ok: false, error: 'bad_request' }, 400);
  }

  const code = String(body.code || '').trim().toUpperCase();
  const text = String(body.text || '').slice(0, 4000);
  if (!isValidCode(code) || !text) {
    return json({ ok: false, error: 'bad_params' }, 400);
  }

  const chatId = await env.LINKS.get(`code:${code}`);
  // Одинаковый ответ для «кода нет» и «лимит по чату» — без оракула валидности.
  if (!chatId || chatNotifyLimiter(String(chatId))) {
    return json({ ok: false, error: 'not_delivered' }, 404);
  }

  const result = await tgCall(env.BOT_TOKEN, 'sendMessage', { chat_id: Number(chatId), text });
  if (!result.ok) return json({ ok: false, error: result.description || 'telegram_error' }, 502);

  // Уведомление — отдельное сообщение ниже панели; удаляем через минуту.
  const messageId = result.result && result.result.message_id;
  if (messageId) {
    ctx.waitUntil(scheduleNotificationDeletion(env, chatId, messageId));
  }
  return json({ ok: true });
}

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);

    if (url.pathname === '/webhook' && request.method === 'POST') {
      return handleWebhook(request, env, ctx);
    }
    if (url.pathname === '/status' && request.method === 'GET') {
      return handleStatus(request, url, env);
    }
    if (url.pathname === '/notify' && request.method === 'POST') {
      return handleNotify(request, env, ctx);
    }

    return new Response('MMChecker relay is running.', { status: 200 });
  },

  // Cron-страховка: раз в минуту подчищает уведомления, чей таймер удаления не успел сработать.
  async scheduled(controller, env) {
    try {
      await cleanupExpiredNotifications(env);
    } catch { /* следующая минута повторит */ }
  },
};