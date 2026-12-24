# The guides

A progressive Market Microstructure, Optimal Execution, Market Making & Quantitative Strategy
Workbook and task-by-task guide to Stratyx, with runnable implementations in Python, JavaScript and
Rust. They are published at
[sigmafield.app/libraries/stratyx](https://sigmafield.app/libraries/stratyx), where the Python and
JavaScript examples execute directly in the page. This folder is their single source of truth, and
every example in it runs in CI across all three languages so the guides and the engine cannot drift
apart.

## Layout

| Path | What it holds |
| --- | --- |
| `contents.json` | The curriculum sidebar: its 11 groups in pedagogical and task order, each with its folder and its pages. |
| `<group>/<page>.md` | A guide chapter. Its file name is its address (`market-making/avellaneda-stoikov-and-hysteresis.md` is published as `guides/avellaneda-stoikov-and-hysteresis`), so no two pages share a name. |
| `../examples/<page>/<example>.py`, `.js`, `.rs` | The chapter's examples: one standalone program in each language. |
| `../examples/<page>/<example>.out` | The deterministic 80-column stdout recorded by `scripts/guides.py --record`. |
| `../examples/<page>/<example>.html` | Any self-contained HTML5 + inline-SVG tearsheet captured from `.show()`. |
| `../examples/Cargo.toml` | The Rust examples compiled together as one unpublished package, `stratyx-guides`. |

## A chapter

A chapter starts with YAML front matter, then an imperative `#` title:

```markdown
---
description: Replay an Avellaneda-Stoikov passive market maker over Level-3 Market-By-Order data and decompose spread, inventory and maker-rebate P&L.
learn: microstructure/3.1
numbers: [2008]
---

# Replay your first L3 strategy
```

- `description` (required): one or two sentences beneath the title describing what the reader will
  build and verify.
- `learn` (optional): the matching SigmaField Learn lesson or module path (e.g.
  `microstructure/3.1`).
- `numbers` (optional): non-result numbers stated in the narrative prose (such as historical years,
  regulatory rules, or model constants) that do not come directly from an example's code or output.

Sections use `##` headings, which populate the page's "On this page" table of contents. Technical
chapters progress from trading-desk intuition and market conventions through governing equations
(`$...$` and `$$...$$`) to runnable multi-language examples and line-by-line blotter/tearsheet
interpretation.

**Examples.** An example appears where a paragraph holds only a link to its primary source file
(`.py` for cross-language or Python pages, `.js` for WebWorker pages, `.rs` for Rust systems pages):

```markdown
[passive-maker.py](../../examples/your-first-l3-replay/passive-maker.py)
```

On SigmaField, that link renders the interactive Python, JavaScript and Rust tabbed runner with its
recorded blotter and HTML tearsheet; on GitHub, the link opens the source file directly.

**Callouts.** Trading-desk conventions, sign rules, and Day-1 microstructure pitfalls appear as
GitHub alerts: `> [!NOTE]`, `> [!TIP]`, or `> [!WARNING]`.

## An example

- **One whole program.** It imports `stratyx`, loads or builds its market feed, universe, or
  mandate, and runs standalone in the browser, in a terminal, or in a notebook.
- **Identical output across languages.** Every cross-language example prints the exact same text in
  Python, JavaScript, and Rust, character for character, and CI fails on any discrepancy.
  Language-specific pages (DataFrame helpers in Python, WebWorker off-thread execution in
  JavaScript, and zero-allocation Tier-2 / `FIX` / `LiveStrategySession` chapters in Rust) include
  only their target language.
- **80 columns.** Every line of `.py`, `.js`, and `.rs` fits within 80 columns.
- **Numbers in the prose.** Every decimal, percentage, basis-point figure, or currency amount in a
  chapter's narrative prose (outside `$...$` / `$$...$$` equations and inline code) must match a
  number given to or printed by that chapter's examples, or be declared in `numbers`.

## Running and recording

```sh
python3 scripts/guides.py --record   # run all examples, sync Cargo.toml & API refs, record outputs
python3 scripts/guides.py            # CI check: run all examples and verify outputs & prose numbers
```
