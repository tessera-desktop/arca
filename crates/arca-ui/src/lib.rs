//! UI layer for Arca, built on the optics stack (`optics-ui` widgets in an
//! `optics-window` window, driven by the `optics-app` application shell). The
//! business logic lives in `arca-engine`; this crate renders [`AppState`] and
//! forwards input events to it.

mod app;
mod audio;
pub mod chooser;
mod content;
mod icons;
pub mod ipc;
mod layout;
mod menus;
mod preview;
mod sidebar;
mod statusbar;
mod tabs;
mod theme;
mod thumbs;
mod toolbar;

#[cfg(test)]
pub(crate) mod test_support;

pub use app::UiApp;
pub use chooser::run_chooser;
pub use preview::run_preview_window;

use arca_engine::state::AppState;

/// Frame exposes named focus. Release it through the live UI context.
fn clear_focus(frame: &mut optics_ui::Frame) {
    // SAFETY: the temporary non-owning view ends before the exclusive
    // frame borrow is used again, as in Optics' Frame::focus.
    unsafe { optics_ui::Ui::borrow_raw(frame.as_raw()) }.clear_focus();
}

/// Runtime DevTools activation policy for every Arca surface (Optics ADR-0195).
///
/// Arca asks for the environment-gated mode, never the unconditional one: the
/// drawer is opt-in via the upstream-standard `OPTICS_DEVTOOLS=1` (or `open`),
/// so a shipped binary shows it to nobody who did not ask. Availability is a
/// compile-time property of the Optics build — release archives strip the
/// DevTools code, overlays, and key bindings out entirely — so this policy can
/// never re-introduce developer UI into a release artifact.
pub(crate) fn devtools_mode() -> optics_app::DevtoolsMode {
    optics_app::DevtoolsMode::Env
}

/// Open the Arca window and run the event loop until it closes.
pub fn run(state: AppState) -> Result<(), optics_app::RunError> {
    // The socket must outlive the event loop and be removed on every exit
    // path (window close, Ctrl+W on the last tab, Ctrl+Q). Holding it in
    // `run`'s frame does exactly that: `IpcServer::drop` unlinks the socket
    // before `run` returns.
    let ipc_server = ipc::IpcServer::start();
    if ipc_server.is_none() {
        log::warn!(target: "arca_ui", "single-instance socket unavailable; paths will not be forwarded here");
    }
    let mut app = UiApp::with_ipc(state, ipc_server).surface_alerts();
    let config = optics_app::Config::new("Arca")?
        .app_id("io.arca.Arca")?
        .size(1040, 700)
        .client_side_decorations();
    let result = run_browser(&mut app, config);
    match &result {
        Ok(()) => log::info!(target: "arca_ui", "window closed"),
        Err(error) => log::error!(target: "arca_ui", "window failed: {error}"),
    }
    result
}

/// Both browser surfaces borrow the same app for the synchronous event loop.
/// The caller can consume the chooser response after the stop hook runs.
fn run_browser(app: &mut UiApp, config: optics_app::Config) -> Result<(), optics_app::RunError> {
    app.preview.windowed = true;
    let app = std::cell::RefCell::new(app);
    optics_app::Application::builder(config.devtools(devtools_mode()))
        .on_start(|host| {
            let mut app = app.borrow_mut();
            app.thumbs.device = host.try_optics_gfx_device();
            app.thumbs.picture.device = host.try_optics_gfx_device();
            app.start(&mut host.ui());
            true
        })
        .on_stop(|host| app.borrow_mut().shutdown(&mut host.ui()))
        .run(|frame, input| app.borrow_mut().build(frame, input))
}
