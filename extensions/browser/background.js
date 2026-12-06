// Service worker: performs the API calls for the content script, so the
// TEFAS page never talks to the local server directly (no CORS, no mixed
// content) and only whitelisted endpoints can be reached.
import { getApi } from "./common.js";

const CODE = /^[A-Z0-9]{2,8}$/;

function buildPath(req) {
  const code = String(req.code || "").toUpperCase();
  if (!CODE.test(code)) throw new Error("geçersiz fon kodu");
  switch (req.endpoint) {
    case "status":
      return `/status/${code}`;
    case "similar":
      return `/similar/${code}?cheaper=true&top=5`;
    default:
      throw new Error("bilinmeyen uç nokta");
  }
}

async function callApi(req) {
  const api = await getApi();
  const url = api + buildPath(req);
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 60_000);
  try {
    const res = await fetch(url, { signal: ctrl.signal, headers: { Accept: "application/json" } });
    const body = await res.json().catch(() => null);
    if (!res.ok) {
      const msg = body && body.error ? body.error : `HTTP ${res.status}`;
      return { ok: false, error: msg, api };
    }
    return { ok: true, data: body, api };
  } catch (e) {
    const reason = e && e.name === "AbortError" ? "zaman aşımı" : "bağlanılamadı";
    return { ok: false, error: `${reason} (${api}) - \`tefas serve\` çalışıyor mu?`, api };
  } finally {
    clearTimeout(timer);
  }
}

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  // Only accept messages from our own content scripts.
  if (sender.id !== chrome.runtime.id || !msg || msg.type !== "tefas-api") return false;
  callApi(msg)
    .catch((e) => ({ ok: false, error: String(e && e.message ? e.message : e) }))
    .then(sendResponse);
  return true; // async response
});
