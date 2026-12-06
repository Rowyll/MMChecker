/**
 * Local Game Notifier — центральный сервер (Cloudflare Worker).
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

// Сравнение строк за постоянное время — чтобы ответ не выдавал секрет побайтово.
function safeEqual(a, b) {
  if (typeof a !== 'string' || typeof b !== 'string') return false;
  const bufA = new TextEncoder().encode(a);
  const bufB = new TextEncoder().encode(b);
  if (bufA.length !== bufB.length) {
    // Всё равно выполняем полный проход, чтобы время не зависело от длины.
    let diff = 0;
    for (let i = 0; i < bufA.length; i++) diff |= bufA[i] ^ (bufB[i % Math.max(bufB.length, 1)] || 0);
    return false;
  }
  let diff = 0;
  for (let i = 0; i < bufA.length; i++) diff |= bufA[i] ^ bufB[i];
  return diff === 0;
}

function checkAppSecret(request, env) {
  return safeEqual(request.headers.get('X-App-Secret'), env.APP_SECRET);
}

// Простой rate limiter на инстанс (best-effort между изолятами Cloudflare).
// Дополняется бесплатными правилами Rate Limiting в дашборде Cloudflare —
// они надёжнее, чем память изолята.
const _hits = new Map(); // ip -> { count, resetAt }
function rateLimited(ip, maxPerMinute) {
  const now = Date.now();
  let entry = _hits.get(ip);
  if (!entry || now >= entry.resetAt) {
    entry = { count: 0, resetAt: now + 60_000 };
    _hits.set(ip, entry);
    if (_hits.size > 10_000) {
      for (const [k, v] of _hits) if (now >= v.resetAt) _hits.delete(k);
    }
  }
  entry.count++;
  return entry.count > maxPerMinute;
}

function clientIp(request) {
  return request.headers.get('CF-Connecting-IP') || 'unknown';
}

// Алфавит кода: заглавные латинские буквы и цифры (36 символов).
const CODE_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789';

function randomCode() {
  // Равномерный код из 6 символов алфавита [A-Z0-9].
  // Отбрасываем значения >= 252 (кратным 36), чтобы модуло не смещало распределение.
  const bytes = new Uint8Array(1);
  let code = '';
  while (code.length < 6) {
    crypto.getRandomValues(bytes);
    if (bytes[0] >= 252) continue; // rejection sampling для равномерности
    code += CODE_ALPHABET[bytes[0] % CODE_ALPHABET.length];
  }
  return code;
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

  // Всегда 200 — иначе Telegram будет ретраить.
  return new Response('OK');
}

async function processMessage(message, env) {
  const chat = message.chat;
  // Отвечаем только в личных чатах.
  if (chat.type !== 'private') return;

  const chatId = chat.id;
  const text = (message.text || '').trim();
  const lower = text.toLowerCase();

  if (lower === '/unlink' || lower === '/stop' || lower === '/отключить') {
    const code = await removeLink(env, chatId);
    await tgCall(env.BOT_TOKEN, 'sendMessage', {
      chat_id: chatId,
      text: code
        ? `Отключено. Код «${code}» больше не используется.\nЧтобы подключиться снова — отправьте боту любое сообщение.`
        : 'Вы и так не подключены. Отправьте боту любое сообщение, чтобы получить номер подключения.',
    });
    return;
  }

  const { code, isNew } = await ensureCode(env, chatId);

  await tgCall(env.BOT_TOKEN, 'sendMessage', {
    chat_id: chatId,
    text: isNew
      ? 'Здравствуйте! Это бот Local Game Notifier.\n\n' +
        `Ваш код подключения: ${code}\n\n` +
        'Введите этот номер в настройках программы (меню «три точки» → Настройки),\n' +
        'и уведомления о найденных матчах будут приходить вам в Telegram.\n\n' +
        'Чтобы отключиться, отправьте боту команду /unlink.'
      : `Вы уже подключены к Local Game Notifier.\nВаш код подключения: ${code}`,
  });
}

async function handleStatus(request, url, env) {
  if (rateLimited(clientIp(request), 60)) return json({ ok: false, error: 'rate_limited' }, 429);
  if (!checkAppSecret(request, env)) return json({ ok: false, error: 'forbidden' }, 403);

  const code = (url.searchParams.get('code') || '').trim().toUpperCase();
  if (!/^[A-Z0-9]{6}$/.test(code)) return json({ ok: false, linked: false, error: 'bad_code' }, 400);

  const chatId = await env.LINKS.get(`code:${code}`);
  return json({ ok: true, linked: !!chatId });
}

async function handleNotify(request, env) {
  if (rateLimited(clientIp(request), 20)) return json({ ok: false, error: 'rate_limited' }, 429);
  if (!checkAppSecret(request, env)) return json({ ok: false, error: 'forbidden' }, 403);

  let body;
  try {
    body = await request.json();
  } catch {
    return json({ ok: false, error: 'bad_request' }, 400);
  }

  const code = String(body.code || '').trim().toUpperCase();
  const text = String(body.text || '').slice(0, 4000);
  if (!/^[A-Z0-9]{6}$/.test(code) || !text) {
    return json({ ok: false, error: 'bad_params' }, 400);
  }

  const chatId = await env.LINKS.get(`code:${code}`);
  if (!chatId) return json({ ok: false, error: 'code_not_found' }, 404);

  const result = await tgCall(env.BOT_TOKEN, 'sendMessage', { chat_id: Number(chatId), text });
  if (!result.ok) return json({ ok: false, error: result.description || 'telegram_error' }, 502);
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
      return handleNotify(request, env);
    }

    return new Response('Local Game Notifier relay is running.', { status: 200 });
  },
};