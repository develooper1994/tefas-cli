// Content script for https://www.tefas.gov.tr/tr/fon-detayli-analiz/<CODE>.
// Renders a small panel (in a closed shadow root) with trading status,
// similar-but-cheaper funds and KAP links. All remote data is inserted with
// textContent, never as HTML.
(() => {
  "use strict";

  const HOST_ID = "tefas-cli-panel-host";
  let currentCode = null;

  function codeFromUrl() {
    const m = location.pathname.match(/\/fon-detayli-analiz\/([A-Za-z0-9]{2,8})\/?$/);
    return m ? m[1].toUpperCase() : null;
  }

  function el(tag, attrs = {}, ...children) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (k === "class") e.className = v;
      else e.setAttribute(k, v);
    }
    for (const c of children) {
      if (c == null) continue;
      e.append(c instanceof Node ? c : document.createTextNode(String(c)));
    }
    return e;
  }

  function api(endpoint, code) {
    return chrome.runtime.sendMessage({ type: "tefas-api", endpoint, code });
  }

  const CSS = `
    :host { all: initial; }
    .panel { position: fixed; right: 16px; bottom: 16px; z-index: 2147483000;
      width: 340px; max-height: 70vh; overflow: auto; font: 13px/1.45 system-ui, sans-serif;
      color: #1f2328; background: #fff; border: 1px solid #d0d7de; border-radius: 10px;
      box-shadow: 0 8px 24px rgba(0,0,0,.15); }
    header { display: flex; justify-content: space-between; align-items: center;
      padding: 8px 12px; background: #0b3d91; color: #fff; border-radius: 10px 10px 0 0; }
    header b { font-size: 13px; }
    button { all: unset; cursor: pointer; padding: 0 4px; font-size: 16px; }
    section { padding: 8px 12px; border-top: 1px solid #eaeef2; }
    h3 { margin: 0 0 4px; font-size: 12px; text-transform: uppercase; color: #57606a; }
    .muted { color: #57606a; }
    .err { color: #cf222e; }
    .ok { color: #1a7f37; font-weight: 600; }
    .bad { color: #cf222e; font-weight: 600; }
    table { width: 100%; border-collapse: collapse; font: inherit; }
    td { padding: 2px 4px; vertical-align: top; }
    td.n { text-align: right; white-space: nowrap; }
    a { color: #0969da; }
    .collapsed section { display: none; }
  `;

  function mount(code) {
    document.getElementById(HOST_ID)?.remove();
    const host = el("div", { id: HOST_ID });
    const root = host.attachShadow({ mode: "closed" });
    const style = el("style");
    style.textContent = CSS;
    const toggle = el("button", { title: "Küçült / büyüt", "aria-label": "Küçült / büyüt" }, "▾");
    const panel = el("div", { class: "panel", role: "complementary", "aria-label": "tefas-cli" });
    const status = el("section", {}, el("h3", {}, "İşlem durumu"), el("div", { class: "muted" }, "yükleniyor…"));
    const similar = el("section", {}, el("h3", {}, "Benzer ama daha ucuz"), el("div", { class: "muted" }, "yükleniyor…"));
    const kap = el("section", {}, el("h3", {}, "KAP"), kapLinks(code));
    panel.append(el("header", {}, el("b", {}, `tefas-cli · ${code}`), toggle), status, similar, kap);
    toggle.addEventListener("click", () => {
      panel.classList.toggle("collapsed");
      toggle.textContent = panel.classList.contains("collapsed") ? "▴" : "▾";
    });
    root.append(style, panel);
    document.body.append(host);
    return { status, similar };
  }

  function replaceBody(section, ...nodes) {
    while (section.childNodes.length > 1) section.lastChild.remove();
    section.append(...nodes);
  }

  function errorNode(msg) {
    return el("div", { class: "err" }, msg);
  }

  function yesNo(v, yes, no) {
    if (v === true) return el("span", { class: "ok" }, yes);
    if (v === false) return el("span", { class: "bad" }, no);
    return el("span", { class: "muted" }, "?");
  }

  function renderStatus(section, res) {
    if (!res || !res.ok) return replaceBody(section, errorNode(res ? res.error : "yanıt yok"));
    const row = Array.isArray(res.data) ? res.data[0] : null;
    if (!row) return replaceBody(section, errorNode("fon bulunamadı"));
    const t = row.trading || {};
    const rows = [
      ["Platform", el("span", {}, row.platform_status_text || row.platform_status || "listede yok")],
      ["Alım", yesNo(t.buy_open, "açık", "kapalı")],
      ["Satım", yesNo(t.sell_open, "açık", "kapalı")],
    ];
    if (row.since) rows.push(["Tarih", el("span", {}, row.since)]);
    if (t.liquidation) rows.push(["Uyarı", el("span", { class: "bad" }, "tasfiye")]);
    const table = el("table");
    for (const [k, v] of rows) table.append(el("tr", {}, el("td", { class: "muted" }, k), el("td", {}, v)));
    const nodes = [table];
    if (t.text) nodes.push(el("div", { class: "muted" }, t.text));
    replaceBody(section, ...nodes);
  }

  function pct(v) {
    return typeof v === "number" ? `%${v.toFixed(2)}` : "–";
  }

  function renderSimilar(section, res, code) {
    if (!res || !res.ok) return replaceBody(section, errorNode(res ? res.error : "yanıt yok"));
    const d = res.data || {};
    const list = Array.isArray(d.similar) ? d.similar : [];
    const head = el("div", { class: "muted" }, `${code} yönetim ücreti: ${pct(d.fee)} · 1y getiri: ${pct(d.return_1y)}`);
    if (!list.length) return replaceBody(section, head, el("div", {}, "Daha düşük ücretli benzer fon yok."));
    const table = el("table");
    table.append(el("tr", { class: "muted" }, el("td", {}, "Fon"), el("td", { class: "n" }, "benzerlik"), el("td", { class: "n" }, "ücret"), el("td", { class: "n" }, "1y")));
    for (const f of list) {
      const c = String(f.code || "");
      if (!/^[A-Z0-9]{2,8}$/.test(c)) continue;
      const link = el("a", { href: `https://www.tefas.gov.tr/tr/fon-detayli-analiz/${c}`, title: String(f.name || "") }, c);
      table.append(
        el(
          "tr",
          {},
          el("td", {}, link),
          el("td", { class: "n" }, typeof f.similarity === "number" ? f.similarity.toFixed(2) : "–"),
          el("td", { class: "n" }, pct(f.fee)),
          el("td", { class: "n" }, pct(f.return_1y)),
        ),
      );
    }
    replaceBody(section, head, table);
  }

  function kapLinks(code) {
    const box = el("div");
    // The fund page itself links to the fund's KAP profile ("KAP Bilgi Adresi").
    const onPage = [...document.querySelectorAll('a[href^="https://www.kap.org.tr/"]')].find((a) =>
      a.href.includes("/fon-bilgileri/"),
    );
    if (onPage) {
      box.append(el("div", {}, el("a", { href: onPage.href, target: "_blank", rel: "noopener noreferrer" }, "KAP fon sayfası")));
    }
    const q = encodeURIComponent(`site:kap.org.tr ${code} fon bildirim`);
    box.append(
      el("div", {}, el("a", { href: "https://www.kap.org.tr/tr/bildirim-sorgu", target: "_blank", rel: "noopener noreferrer" }, "KAP bildirim sorgu")),
      el("div", {}, el("a", { href: `https://duckduckgo.com/?q=${q}`, target: "_blank", rel: "noopener noreferrer" }, `KAP'ta "${code}" ara`)),
    );
    return box;
  }

  async function run() {
    const code = codeFromUrl();
    if (!code || code === currentCode) return;
    currentCode = code;
    const { status, similar } = mount(code);
    const [st, sim] = await Promise.all([api("status", code), api("similar", code)]);
    if (code !== currentCode) return; // navigated away meanwhile
    renderStatus(status, st);
    renderSimilar(similar, sim, code);
  }

  // The site is a Next.js app: follow client-side navigations too.
  let last = location.href;
  new MutationObserver(() => {
    if (location.href !== last) {
      last = location.href;
      run();
    }
  }).observe(document, { subtree: true, childList: true });
  run();
})();
