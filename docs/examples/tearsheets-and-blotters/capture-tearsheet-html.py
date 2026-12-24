import stratyx
from stratyx import Strategy, datasets

feed = datasets.l3_equity_feed()
maker = Strategy.avellaneda_stoikov(
    risk_aversion_gamma=0.05,
    intensity_kappa=1.2,
    volatility_ticks=2.0,
    horizon_sec=30.0,
    quote_lots=25,
    max_inventory_lots=250,
    hysteresis_ticks=1,
)
run = feed.replay(maker)

blotter_lines = run.to_text().splitlines()
max_cols = max(len(line) for line in blotter_lines)
print(f"Blotter lines={len(blotter_lines)} max_width={max_cols}")
for line in blotter_lines[:4]:
    print(line)

captured: list[str] = []
stratyx.set_show_handler(captured.append)
run.show()
stratyx.set_show_handler(None)

html = captured[0]
svg_count = html.count("<svg")
has_doctype = str(html.startswith("<!DOCTYPE html>")).lower()
has_themes = str(("lg-light" in html) and ("lg-dark" in html)).lower()
print(
    f"Captured HTML: count={len(captured)} "
    f"doctype={has_doctype} "
    f"svgs={svg_count} dual_logos={has_themes}"
)
