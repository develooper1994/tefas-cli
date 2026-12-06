"""Minimal client for the `tefas serve` HTTP API (standard library only).

Start the server first:

    tefas serve                      # listens on http://127.0.0.1:8787

Then, from any Python code (scripts, notebooks, AI agents):

    from tefas_cli.http import TefasAPI     # tefas-cli wheel (GitHub Releases)
    # or, without installing: put bindings/python on sys.path and
    # `from tefas_api import TefasAPI` (single stdlib-only file)

    api = TefasAPI()
    api.operations()                                   # names + default payloads
    api.query("fonUnvanAra", aramaMetni="tera")        # search funds by name
    api.query("fonFiyatBilgiGetir", fonKodu="TLY", periyod=12)
    api.query("getFplUyeBazliIslemHacmi", yil="2026", hafta="48")
    api.fund("TLY")                                    # parsed fund detail page
    api.status("TLY", "AAL")      # platform status + buy/sell open/closed
    api.funds("kapali")           # funds closed to trading (aktif/kapali/pasif/all)
    api.changes()                 # added/removed/renamed/status-changed funds

`query()` returns the raw TEFAS JSON (the server's `data` field). Pass
`raw=True` to also get `payload` (what was sent) and `status`
(`ok` / `empty` / `error`).
"""

from __future__ import annotations

import json
import os
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

DEFAULT_BASE_URL = os.environ.get("TEFAS_API_URL", "http://127.0.0.1:8787")


class TefasAPIError(RuntimeError):
    pass


class TefasAPI:
    def __init__(self, base_url: str = DEFAULT_BASE_URL, timeout: float = 60.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.timeout = timeout

    def _request(self, method: str, path: str, body: Any = None) -> Any:
        data = None if body is None else json.dumps(body).encode("utf-8")
        req = urllib.request.Request(
            self.base_url + path,
            data=data,
            method=method,
            headers={"Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            detail = e.read().decode("utf-8", "replace")
            raise TefasAPIError(f"{e.code} {path}: {detail}") from None

    def health(self) -> bool:
        return bool(self._request("GET", "/health").get("ok"))

    def operations(self) -> list[dict]:
        return self._request("GET", "/operations")["operations"]

    def operation(self, name: str) -> dict:
        return self._request("GET", f"/operations/{urllib.parse.quote(name)}")

    def query(
        self,
        name: str,
        payload: dict | None = None,
        *,
        replace: bool = False,
        raw: bool = False,
        **fields: Any,
    ) -> Any:
        """Run an operation. `fields` / `payload` override default payload keys;
        `replace=True` sends `payload` as the whole request body."""
        body = dict(payload or {})
        body.update(fields)
        path = f"/query/{urllib.parse.quote(name)}"
        if replace:
            path += "?replace=true"
        result = self._request("POST", path, body)
        return result if raw else result.get("data")

    def fund(self, code: str) -> dict:
        return self._request("GET", f"/fund/{urllib.parse.quote(code)}")

    def status(self, *codes: str, page: bool = True) -> list[dict]:
        """Platform status (aktif / isleme_kapali / pasif, since when) and,
        unless page=False, the buy/sell state from the fund detail page."""
        path = "/status/" + urllib.parse.quote(",".join(codes))
        return self._request("GET", path + ("" if page else "?page=false"))

    def funds(self, status: str = "all") -> list[dict]:
        return self._request("GET", "/funds?" + urllib.parse.urlencode({"status": status}))

    def changes(self, update: bool = True) -> dict:
        """Diff against the server's saved registry (first call creates it)."""
        return self._request("GET", "/changes" + ("" if update else "?update=false"))

    def _get(self, path: str, **params: Any) -> Any:
        q = {
            k: str(v).lower() if isinstance(v, bool) else v
            for k, v in params.items()
            if v is not None
        }
        return self._request("GET", path + ("?" + urllib.parse.urlencode(q) if q else ""))

    def screen(self, q: str | None = None, **filters: Any) -> dict:
        """Fund screener: Turkish sentence plus type, max_fee, tefas, limit."""
        return self._get("/screen", q=q, **filters)

    def similar(self, code: str, top: int = 10, cheaper: bool = False) -> dict:
        return self._get(f"/similar/{urllib.parse.quote(code)}", top=top, cheaper=cheaper)

    def real_return(self, cpi: float, period: str = "1y", type: str = "YAT", top: int = 25) -> dict:
        return self._get("/real-return", cpi=cpi, period=period, type=type, top=top)

    def flows(
        self, platform: str = "tefas", year: int | None = None, week: int | None = None
    ) -> dict:
        return self._get("/flows", platform=platform, year=year, week=week)

    def graveyard(self) -> dict:
        return self._get("/graveyard")

    def history(self, code: str, months: int = 12) -> dict:
        return self._get(f"/history/{urllib.parse.quote(code)}", months=months)


if __name__ == "__main__":
    import sys

    api = TefasAPI()
    if len(sys.argv) < 2:
        for op in api.operations():
            print(f"{op['name']:<34} {op['description']}")
    else:
        kv = dict(a.split("=", 1) for a in sys.argv[2:])
        print(json.dumps(api.query(sys.argv[1], **kv), ensure_ascii=False, indent=2))
