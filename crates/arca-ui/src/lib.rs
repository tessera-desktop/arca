//! UI layer for Arca, built on the optics stack (`optics-ui` widgets in an
//! `optics-window` window, driven by the `optics-app` application shell). The
//! business logic lives in `arca-engine`; this crate renders [`AppState`] and
//! forwards input events to it.

mod app;
pub mod chooser;
mod content;
mod device;
mod icons;
pub mod ipc;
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

use arca_engine::state::AppState;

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
    let app = std::rc::Rc::new(std::cell::RefCell::new(
        UiApp::with_ipc(state, ipc_server).surface_alerts(),
    ));
    let app_start = app.clone();
    let app_build = app.clone();
    let app_stop = app.clone();
    let config = optics_app::Config::new("Arca")?
        .app_id("io.arca.Arca")?
        .size(1040, 700)
        .devtools(devtools_mode());
    let result = optics_app::Application::builder(config)
        // Borrow the optics-window-owned device for thumbnail uploads and
        // register the icon set on the window's ui context.
        .on_start(move |host: optics_app::StartHost| {
            device::set_device(host.optics_gfx_device().as_raw());
            app_start.borrow_mut().start(&mut host.ui());
            log::info!(target: "arca_ui", "window started");
            true
        })
        // Cleanly release GPU textures and icons before the shell tears down
        // the device and ui context (ADR-0045).
        .on_stop(move |host: optics_app::StopHost| {
            app_stop.borrow_mut().shutdown(&mut host.ui());
            device::clear_device();
        })
        .run(move |frame, input| app_build.borrow_mut().build(frame, input));
    match &result {
        Ok(()) => log::info!(target: "arca_ui", "window closed"),
        Err(error) => log::error!(target: "arca_ui", "window failed: {error}"),
    }
    result
}
