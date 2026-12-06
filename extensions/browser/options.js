import { DEFAULT_API, getApi, normalizeApi, originPattern } from "./common.js";

const input = document.getElementById("api");
const msg = document.getElementById("msg");

function say(text, cls) {
  msg.textContent = text;
  msg.className = cls || "";
}

async function ensurePermission(api) {
  const origins = [originPattern(api)];
  if (await chrome.permissions.contains({ origins })) return true;
  return chrome.permissions.request({ origins });
}

document.getElementById("save").addEventListener("click", async () => {
  const api = normalizeApi(input.value);
  if (!api) return say("Geçerli bir http(s) adresi girin.", "err");
  if (!(await ensurePermission(api))) return say("Bu adres için izin verilmedi.", "err");
  await chrome.storage.sync.set({ api });
  input.value = api;
  say("Kaydedildi.", "ok");
});

document.getElementById("reset").addEventListener("click", async () => {
  await chrome.storage.sync.set({ api: DEFAULT_API });
  input.value = DEFAULT_API;
  say("Varsayılan adres kaydedildi.", "ok");
});

document.getElementById("test").addEventListener("click", async () => {
  const api = normalizeApi(input.value) || (await getApi());
  say("Deneniyor…");
  try {
    const res = await fetch(`${api}/health`);
    say(res.ok ? `Bağlandı: ${api}` : `HTTP ${res.status}`, res.ok ? "ok" : "err");
  } catch {
    say(`Bağlanılamadı: ${api} - \`tefas serve\` çalışıyor mu?`, "err");
  }
});

getApi().then((api) => {
  input.value = api;
});
