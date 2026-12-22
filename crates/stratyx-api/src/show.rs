//! Uniform report presentation contract ([`Show`], [`ShowHandler`], [`set_show_handler`])
//! shared across Rust, Python (`PyO3`), and browser WebAssembly (`wasm-bindgen`).

use std::cell::RefCell;

use stratyx_core::Result;
use stratyx_reports::{Report, ReportTheme};

/// Thread-local callback invoked by [`Show::show`] to open or render a self-contained HTML5 tearsheet.
pub type ShowHandler = Box<dyn Fn(&str) -> Result<()>>;

thread_local! {
    static SHOW_HANDLER: RefCell<Option<ShowHandler>> = RefCell::new(None);
}

/// Registers or clears (`None`) the thread-local [`ShowHandler`] invoked when [`Show::show`] runs.
///
/// Host runtimes (`stratyx` native `io` feature, Python Jupyter/browser launcher, or SigmaField
/// Trading WebAssembly workstation) install their display hook here without coupling pure-Rust
/// analytical engines to OS processes or browser DOM globals.
pub fn set_show_handler(handler: Option<ShowHandler>) {
    SHOW_HANDLER.with(|slot| {
        *slot.borrow_mut() = handler;
    });
}

/// Dispatches rendered `html` through the active thread-local [`ShowHandler`] if one is installed.
///
/// # Errors
///
/// Propagates any error returned by the active [`ShowHandler`].
pub fn dispatch_show_html(html: &str) -> Result<()> {
    SHOW_HANDLER.with(|slot| {
        if let Some(handler) = slot.borrow().as_ref() {
            handler(html)
        } else {
            Ok(())
        }
    })
}

/// Uniform presentation trait implemented by [`Report`] and all Tier-1 workflow outputs.
pub trait Show {
    /// Underlying structured [`Report`] document.
    fn report(&self) -> &Report;

    /// Renders the deterministic 80-column plain-text desk blotter.
    #[must_use]
    fn to_text(&self) -> String {
        self.report().to_text()
    }

    /// Renders the self-contained, zero-CDN, auto-light/dark HTML5 tearsheet with inline SVG charts.
    #[must_use]
    fn to_html(&self) -> String {
        self.report().to_html()
    }

    /// Renders the HTML5 tearsheet with an explicit [`ReportTheme`].
    #[must_use]
    fn to_html_with_theme(&self, theme: ReportTheme) -> String {
        self.report().to_html_with_theme(theme)
    }

    /// Presents the HTML5 tearsheet via the active [`ShowHandler`] (Jupyter, browser tab, or custom sink).
    ///
    /// # Errors
    ///
    /// Propagates errors from the active [`ShowHandler`].
    fn show(&self) -> Result<()> {
        let html = self.to_html();
        dispatch_show_html(&html)
    }
}

impl Show for Report {
    fn report(&self) -> &Report {
        self
    }
}
