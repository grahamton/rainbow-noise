export const LOG_KEY = 'rainbow-noise-log-v1';
export const ACTIVE_KEY = 'rainbow-noise-active-v1';
export const MAX_ENTRIES = 120;

export function formatStamp(date = new Date()) {
  const pad = n => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

export function createPlaybackLog({
  storage = globalThis.localStorage,
  now = () => new Date(),
  limit = MAX_ENTRIES
} = {}) {
  function entries() {
    try {
      const raw = storage?.getItem(LOG_KEY);
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter(item => typeof item === 'string') : [];
    } catch {
      return [];
    }
  }

  function record(message) {
    const line = `${formatStamp(now())} ${message}`;
    try {
      const next = entries();
      next.push(line);
      if (next.length > limit) next.splice(0, next.length - limit);
      storage?.setItem(LOG_KEY, JSON.stringify(next));
    } catch {}
    return line;
  }

  function setActive(active) {
    try {
      if (active) storage?.setItem(ACTIVE_KEY, formatStamp(now()));
      else storage?.removeItem(ACTIVE_KEY);
    } catch {}
  }

  function checkUncleanExit() {
    let since = null;
    try {
      since = storage?.getItem(ACTIVE_KEY) || null;
      if (since) storage?.removeItem(ACTIVE_KEY);
    } catch {
      return null;
    }
    if (!since) return null;
    record(`previous session ended while playing (since ${since})`);
    return since;
  }

  function format() {
    return entries().join('\n');
  }

  function clear() {
    try {
      storage?.removeItem(LOG_KEY);
      storage?.removeItem(ACTIVE_KEY);
    } catch {}
  }

  return { entries, record, setActive, checkUncleanExit, format, clear };
}
