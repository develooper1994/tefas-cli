"""Offline tests run everywhere; set TEFAS_LIVE=1 for tests against tefas.gov.tr."""

import json
import os
import re
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

import pytest
from tefas_cli import Tefas, TefasAPI, TefasError, __version__, to_frame, tools

LIVE = os.environ.get("TEFAS_LIVE") == "1"


def test_version_and_tools():
    # SemVer from Cargo, pre-releases included (e.g. "1.0.0-rc.1").
    assert re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?", __version__)
    names = {t["name"] for t in tools()}
    for expected in ("fund_status", "screen_funds", "similar_funds", "archive_query"):
        assert expected in names
    for t in tools():
        assert t["inputSchema"]["type"] == "object"


def test_http_client_against_fake_server():
    seen = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):  # noqa: N802
            seen.append(self.path)
            body = json.dumps({"path": self.path, "data": [1]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *args):
            pass

    srv = HTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    try:
        api = TefasAPI(f"http://127.0.0.1:{srv.server_address[1]}")
        api.similar("AAL", cheaper=True)
        api.screen("hisse fonları", limit=5)
        api.status("TLY", "AAL", page=False)
    finally:
        srv.shutdown()
    assert seen[0] == "/similar/AAL?top=10&cheaper=true"
    assert seen[1].startswith("/screen?q=hisse")
    assert seen[2] == "/status/TLY%2CAAL?page=false"


def test_to_frame():
    pd = pytest.importorskip("pandas")
    df = to_frame({"prices": [{"date": "2026-12-01", "price": 1.0}]})
    assert isinstance(df, pd.DataFrame) and list(df.columns) == ["date", "price"]


@pytest.mark.skipif(not LIVE, reason="set TEFAS_LIVE=1")
def test_live_status_and_screen():
    t = Tefas(timeout=40)
    st = t.status("AAL", page=False)[0]
    assert st["code"] == "AAL" and st["platform_status"] in ("aktif", "isleme_kapali", "pasif")
    rows = t.screen("para piyasası fonları", limit=3)
    assert 0 < len(rows) <= 3
    with pytest.raises(TefasError):
        t.call("no_such_tool")
