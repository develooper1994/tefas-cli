"""Offline tests run everywhere; set TEFAS_LIVE=1 for tests against tefas.gov.tr."""

import json
import os
import re
import sqlite3
import subprocess  # noqa: S404
import sysconfig
import threading
from contextlib import closing
from http.server import BaseHTTPRequestHandler, HTTPServer
from importlib.metadata import version
from pathlib import Path

import pytest
from packaging.version import Version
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


@pytest.fixture
def synthetic_archive(tmp_path):
    db = tmp_path / "tefas.sqlite"
    with closing(sqlite3.connect(db)) as conn:
        conn.executescript(
            """
            CREATE TABLE prices (code TEXT, date TEXT, price REAL);
            CREATE TABLE funds (name TEXT);
            CREATE TABLE runs (started TEXT, kind TEXT, detail TEXT);
            CREATE TABLE local_ingestion_last_run (dataset TEXT PRIMARY KEY,
                outcome TEXT NOT NULL, at_utc TEXT NOT NULL);
            INSERT INTO prices VALUES ('TLY', '2026-07-01', 2.5);
            INSERT INTO local_ingestion_last_run
                VALUES ('prices', 'updated', '2026-07-01T10:00:00Z');
            """
        )
    return db


def test_installed_wheel_native_archive_query(synthetic_archive, monkeypatch):
    class RejectProxy(BaseHTTPRequestHandler):
        def do_CONNECT(self):  # noqa: N802
            self.send_error(403)

        def log_message(self, *args):
            pass

    # The legacy native constructor may preflight. This proxy never forwards it.
    monkeypatch.setenv("TEFAS_DB", str(synthetic_archive))
    with HTTPServer(("127.0.0.1", 0), RejectProxy) as srv:
        thread = threading.Thread(target=srv.serve_forever, daemon=True)
        thread.start()
        try:
            origin = f"http://127.0.0.1:{srv.server_address[1]}"
            client = Tefas(timeout=1, base_url=origin, proxy=origin, flags=["--backend", "reqwest"])
            assert client.archive_query("SELECT date, price FROM prices WHERE code='TLY'") == [
                {"date": "2026-07-01", "price": 2.5}
            ]
        finally:
            srv.shutdown()
            thread.join()


def test_installed_wheel_console_local_status(synthetic_archive, monkeypatch):
    assert Version(version("tefas-cli")) == Version(__version__)
    scripts = Path(sysconfig.get_path("scripts"))
    tefas = scripts / ("tefas.exe" if os.name == "nt" else "tefas")

    # This would prevent legacy client construction, but local status must not initialize it.
    monkeypatch.setenv("TEFAS_BACKEND_NETWORK", "reqwest")
    monkeypatch.setenv("TEFAS_BASEURL", "http://127.0.0.1:1")
    monkeypatch.setenv("TEFAS_PROXY", "not a URL")

    def run(*args):
        return subprocess.check_output([str(tefas), *args], text=True, timeout=10)  # noqa: S603

    assert run("--version").strip() == f"tefas {__version__}"
    assert json.loads(
        run("status", "--local", "--format", "json", "--db", str(synthetic_archive))
    ) == {
        "api_version": "v1",
        "dataset": "prices",
        "source": "local",
        "coverage_days": None,
        "last_run": {"outcome": "updated", "at_utc": "2026-07-01T10:00:00Z"},
    }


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
