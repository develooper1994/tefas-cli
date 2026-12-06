// Shared helpers (ES module, used by background.js and options.js).

export const DEFAULT_API = "http://127.0.0.1:8787";

/** Normalise a user supplied API base URL; returns null when invalid. */
export function normalizeApi(value) {
  try {
    const u = new URL(String(value || "").trim());
    if (u.protocol !== "http:" && u.protocol !== "https:") return null;
    return u.origin + u.pathname.replace(/\/+$/, "");
  } catch {
    return null;
  }
}

/** Host permission pattern for an API base URL. */
export function originPattern(api) {
  const u = new URL(api);
  return `${u.protocol}//${u.hostname}${u.port ? ":" + u.port : ""}/*`;
}

export async function getApi() {
  const { api } = await chrome.storage.sync.get({ api: DEFAULT_API });
  return normalizeApi(api) || DEFAULT_API;
}
