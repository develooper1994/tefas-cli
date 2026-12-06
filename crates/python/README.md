# tefas-cli (Python)

Turkish investment and pension fund data from [tefas.gov.tr](https://www.tefas.gov.tr):
prices, returns, sizes, portfolio allocation, fund status (işleme kapalı, alım/satım
kapalı, pasif, adı değişti), screening from a Turkish sentence, look-alike funds,
real returns, money flows, a local archive and an MCP server.

```bash
# Wheels are attached to each GitHub release (not on PyPI).
TAG=v1.0.0-rc.2                  # a tag from the Releases page
pip install --no-index --pre --find-links "https://github.com/develooper1994/tefas-cli/releases/expanded_assets/$TAG" tefas-cli
pip install pandas               # optional, for to_frame()
```

```python
from tefas_cli import Tefas, to_frame

t = Tefas()
t.status("TLY")            # [{'platform_status': 'isleme_kapali', 'since': '2025-07-04',
                           #   'trading': {'buy_open': False, 'sell_open': False, ...}}]
t.screen("son 1 yılda %50+ getiri, ücret %2 altı, TEFAS'ta hisse fonları")
t.similar("AAL", cheaper=True)          # same portfolio, lower fee
t.real_returns(cpi=31.5)                 # inflation-adjusted ranking
t.flows("befas")                         # weekly money flow by fund type
to_frame(t.history("TLY", months=12))    # pandas DataFrame
t.query("fonFiyatBilgiGetir", fonKodu="TLY", periyod=12)   # any raw operation
```

The same package installs the `tefas` command (`tefas status TLY`, `tefas screen ...`,
`tefas mcp`, `tefas serve`, `tefas archive update` ...). `tefas_cli.http.TefasAPI` is a
stdlib-only client for a running `tefas serve`.

For a fund's KAP disclosures use [kap-cli](https://github.com/develooper1994/kap-cli).
Source, Rust crates and docs: <https://github.com/develooper1994/tefas-cli>.

Not investment advice.
