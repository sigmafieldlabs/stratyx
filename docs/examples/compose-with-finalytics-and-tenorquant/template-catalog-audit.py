from stratyx import strategy_templates

templates = strategy_templates()
archetypes = [
    "agency_execution",
    "market_making",
    "proprietary_alpha",
    "machine_learning",
]
speeds = ["hft", "mft", "lft"]

print(f"Canonical templates: {len(templates)}")
for arch in archetypes:
    cnt = sum(1 for t in templates if t["archetype"] == arch)
    print(f"  archetype {arch:<18}: {cnt}")
print(
    "  speeds "
    + " ".join(
        f"{sp.upper()}={sum(1 for t in templates if t['speed'] == sp)}"
        for sp in speeds
    )
)
for idx in (0, 2, 5, 14):
    t = templates[idx]
    print(
        f"[{t['speed'].upper()}] {t['id']:<34} "
        f"params={len(t['params'])} assets={len(t['asset_classes'])}"
    )
