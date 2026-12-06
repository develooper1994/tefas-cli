"""Turkish investment and pension fund data from tefas.gov.tr.

    >>> from tefas_cli import Tefas
    >>> t = Tefas()
    >>> t.status("TLY")[0]["platform_status"]          # 'isleme_kapali'
    >>> t.screen("son 1 yılda %50+ getiri, ücret %2 altı, TEFAS'ta hisse fonları")
    >>> t.similar("AAL", cheaper=True)
    >>> t.history("TLY", months=12)                      # [{'date': ..., 'price': ...}]
    >>> to_frame(t.history("TLY")["prices"])            # pandas DataFrame (optional)

The Rust core does the HTTP work (with the same WAF handling as the `tefas`
command, which this package also installs). `TefasAPI` in
:mod:`tefas_cli.http` is a stdlib-only client for a running `tefas serve`.
For KAP disclosures of a fund see kap-cli.
"""

from __future__ import annotations

import json
from collections.abc import Iterable
from typing import Any

from ._native import Client as _Client
from ._native import run_cli, tool_definitions, version
from .http import TefasAPI, TefasAPIError

__all__ = [
    "Tefas",
    "TefasError",
    "TefasAPI",
    "TefasAPIError",
    "to_frame",
    "run_cli",
    "tools",
    "__version__",
]

__version__ = version()


class TefasError(RuntimeError):
    """A TEFAS request or tool call failed."""


def tools() -> list[dict]:
    """Every tool with its JSON schema (same as the MCP server's tools/list)."""
    return json.loads(tool_definitions())


class Tefas:
    """Client for tefas.gov.tr.

    ``timeout`` (seconds), ``base_url``, ``proxy`` and ``persona`` map to the
    CLI's global flags; ``flags`` passes any other global flag verbatim.
    """

    def __init__(
        self,
        *,
        timeout: int | None = None,
        base_url: str | None = None,
        proxy: str | None = None,
        persona: str | None = None,
        flags: Iterable[str] = (),
    ) -> None:
        args: list[str] = []
        if timeout is not None:
            args += ["--timeout", str(timeout)]
        if base_url:
            args += ["--base-url", base_url]
        if proxy:
            args += ["--proxy", proxy]
        if persona:
            args += ["--persona", persona]
        args += list(flags)
        self._client = _Client(args)

    # -- generic -----------------------------------------------------------

    def call(self, tool: str, **args: Any) -> Any:
        """Run any tool from :func:`tools` with keyword arguments."""
        payload = {k: v for k, v in args.items() if v is not None}
        try:
            return json.loads(self._client.call(tool, json.dumps(payload, ensure_ascii=False)))
        except RuntimeError as e:
            raise TefasError(str(e)) from None

    # -- raw API -----------------------------------------------------------

    def operations(self) -> list[dict]:
        return self.call("list_operations")["operations"]

    def query(
        self, name: str, payload: dict | None = None, *, replace: bool = False, **fields: Any
    ) -> Any:
        """Run a raw operation; fields override the default payload. Returns the TEFAS JSON."""
        body = dict(payload or {})
        body.update(fields)
        return self.call("query_operation", name=name, payload=body, replace=replace or None)[
            "data"
        ]

    def fund(self, code: str) -> dict:
        """Parsed fund detail page."""
        return self.call("fund_page", code=code)

    # -- status and changes ---------------------------------------------------

    def status(self, *codes: str, page: bool = True) -> list[dict]:
        """Platform status (aktif / isleme_kapali / pasif, since) and buy/sell state."""
        return self.call("fund_status", codes=list(codes), page=page)["funds"]

    def funds(self, status: str = "all") -> list[dict]:
        return self.call("list_funds", status=status)["funds"]

    def changes(self, update: bool = True) -> dict:
        """Added/removed/renamed/status-changed funds vs the saved registry."""
        return self.call("fund_changes", update=update)

    # -- analysis -------------------------------------------------------------

    def screen(self, query: str | None = None, **filters: Any) -> list[dict]:
        """Find funds from a Turkish sentence and/or filters (fund_type, categories,
        min_return={"1y": 50}, max_fee, tefas, min_risk, max_risk, sort, limit)."""
        return self.call("screen_funds", query=query, **filters)["funds"]

    def similar(self, code: str, top: int = 10, cheaper: bool = False) -> dict:
        return self.call("similar_funds", code=code, top=top, cheaper=cheaper)

    def real_returns(
        self,
        cpi: float,
        period: str = "1y",
        fund_type: str = "YAT",
        codes: list[str] | None = None,
        top: int = 25,
    ) -> list[dict]:
        return self.call(
            "real_returns", cpi=cpi, period=period, fund_type=fund_type, codes=codes, top=top
        )["rows"]

    def flows(
        self, platform: str = "tefas", year: int | None = None, week: int | None = None
    ) -> dict:
        return self.call("money_flows", platform=platform, year=year, week=week)

    def graveyard(self) -> dict:
        return self.call("graveyard")

    def history(self, code: str, months: int = 12) -> dict:
        return self.call("price_history", code=code, months=months)

    def portfolio(self, holdings: list[dict], drop: float = 5.0) -> dict:
        """holdings: [{"code": "TLY", "quantity": 100, "cost": 2.5}, ...]"""
        return self.call("portfolio_check", holdings=holdings, drop=drop)

    def bulletin(self, top: int = 10) -> str:
        """Weekly bulletin as Markdown."""
        return self.call("weekly_bulletin", top=top)["markdown"]

    def archive_query(self, sql: str, limit: int = 500) -> list[dict]:
        """Read-only SQL on the archive (TEFAS_DB env, default tefas.sqlite)."""
        return self.call("archive_query", sql=sql, limit=limit)["rows"]


def to_frame(rows: Any):
    """Rows (list of dicts, or a dict holding one such list) as a pandas DataFrame."""
    try:
        import pandas as pd
    except ImportError as e:  # pragma: no cover
        raise ImportError("to_frame needs pandas: pip install 'tefas-cli[pandas]'") from e
    if isinstance(rows, dict):
        lists = [v for v in rows.values() if isinstance(v, list)]
        rows = lists[0] if lists else [rows]
    return pd.json_normalize(rows)
