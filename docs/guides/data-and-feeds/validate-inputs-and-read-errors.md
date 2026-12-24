---
description: Catch multi-issue ValidationError reports across Python, JavaScript and Rust to diagnose every malformed CSV row or invalid mandate parameter in one pass.
---

# Validate inputs and read errors

Fixing a 10-million-row tick file or a complex execution mandate one exception at a time wastes
hours. Stratyx validates CSV streams and domain builders into an accumulated `ValidationReport`,
returning **every** independent row or field violation together with its exact path and constraint
message:

- **Python:** Raises `sx.ValidationError` (a `ValueError` subclass) carrying `err.issues`, a list of
  `{"path": str, "message": str}` dictionaries.
- **JavaScript:** Throws an `Error` with `err.name === "ValidationError"` and an `err.issues` array
  of `{ path, message }` objects.
- **Rust:** Returns `Err(Error::Validation(report))`, where `report.issues` is a
  `Vec<ValidationIssue>`.

## Diagnose multiple malformed CSV rows at once

Pass a three-row Level-3 CSV containing a non-numeric nanosecond timestamp on row `0`, an unknown
order side (`Hold`) on row `1`, and a negative limit price (`-185.01`) on row `2`:

[malformed-l3-csv.py](../../examples/validate-inputs-and-read-errors/malformed-l3-csv.py)

Instead of halting at `rows[0].ts_ns`, `Feed.from_l3_csv` scans the remaining records and reports
all `3` zero-indexed row/column paths (`rows[0].ts_ns`, `rows[1].side`, and `rows[2].price`) in a
single `ValidationError`.

> [!NOTE]
> CSV row indices in `rows[i].<column>` are zero-based relative to the first data record beneath the
> header line (`rows[0]` is line `2` of the file).

## Inspect multi-field domain constraint errors

Strategy specifications, risk policies, and parent-order mandates share the exact same multi-issue
reporting contract. Construct an `OrderMandate` that simultaneously violates four independent
economic bounds (`total_qty = -500.0`, `slices = 1`, `arrival_price = 0.0`, and
`temp_impact_eta = -0.01`):

[invalid-mandate-issues.py](../../examples/validate-inputs-and-read-errors/invalid-mandate-issues.py)

All `4` domain issues (`mandate.total_qty`, `mandate.slices`, `mandate.arrival_price`, and
`mandate.temp_impact_eta`) arrive together, making it straightforward to highlight every invalid
field in a trading UI or configuration audit log simultaneously.
