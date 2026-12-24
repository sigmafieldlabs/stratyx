---
description: Install Stratyx 0.1.0 in Python, JavaScript or Rust and verify that the deterministic microstructure engine runs.
numbers: [0.1, 3.10, 1.88, 2.5]
---

# Install Stratyx

Stratyx compiles a single Rust algorithmic trading, Level-3 order-book, optimal execution and
Transaction Cost Analysis (`TCA`) engine into packages for Python, JavaScript and Rust. Install the
package for your working language; you do not need a local Rust toolchain to run Python or
JavaScript.

## Install the package

These guides accompany the `Stratyx 0.1.0` release:

| Language | Command |
| --- | --- |
| Python | `pip install stratyx==0.1.0` |
| JavaScript | `npm install stratyx@0.1.0` |
| Rust | `cargo add stratyx@0.1.0` |

Python requires Python 3.10 or later and ships with zero required runtime dependencies: numerical
vectors return PEP 3118 `array('d')` buffers out of the box and upgrade automatically to
`numpy.ndarray` when NumPy is present. Install the optional array or DataFrame extras when your
research pipeline exchanges NumPy arrays, Polars DataFrames or Apache Arrow tables:

```sh
pip install "stratyx[numpy]==0.1.0"
pip install "stratyx[polars]==0.1.0"
```

JavaScript includes full TypeScript declarations and runs identically in Node.js, browsers and Web
Workers (~2.5 MB WebAssembly binary with zero external network dependencies). Rust requires
Rust 1.88 or later.

## Check the installation

Print the compiled engine's semantic version. Calling `version()` across Python, JavaScript or Rust
confirms that the native extension or WebAssembly module is loaded and ready:

[version.py](../../examples/install/version.py)

> [!NOTE]
> Python also exposes the package version string on `sx.__version__`. Both `sx.__version__` and
> `sx.version()` return `0.1.0`.

## Initialize in a browser

Node.js initializes the WebAssembly module automatically on import. In a browser bundle or a
dedicated Web Worker, import the default initializer and `await init()` once before calling any
engine function:

```js
import init, { version } from "stratyx";

await init();
console.log(version());
```

Every interactive example on this site performs that initialization step automatically. Separate
Web Workers each hold their own linear WebAssembly memory and run their own `await init()`.

## Choose Cargo feature flags

In Rust, the `stratyx` facade crate re-exports the practitioner front door at the root and in
`stratyx::prelude::*`, while keeping heavy I/O and live networking gated behind Cargo features:

| Feature | Purpose |
| --- | --- |
| `std` / no-default | `default-features = false` compiles cleanly to `wasm32-unknown-unknown` with zero OS, file or socket dependencies. |
| `io` | Enables `stratyx::io` filesystem helpers (`read_l3_feed`, `read_universe_bars`, `read_fills_tca`, `write_html`). |
| `parquet` | Enables Apache Arrow, Parquet byte/file codecs and `.dbn.zst` Zstandard frame decompression. |
| `live-net` / `live` | Enables asynchronous Tokio `FIX 4.2/4.4` and WebSocket live/paper gateway sessions (`stratyx::live`). |

> [!TIP]
> Every 80-column Stratyx blotter stamps the engine version (`0.1.0`) in its footer so archived
> backtests, TCA audits and execution schedules remain traceable across upgrades.
