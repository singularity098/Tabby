//! Tabby on the desktop: a Slint window over `tabby-core`'s session.

mod app;
mod desktop;
mod draw;
mod icons;

slint::include_modules!();

/// What the command line asked for.
#[derive(Default)]
pub struct StartOptions {
    pub open: Option<std::path::PathBuf>,
    pub fullscreen: Option<bool>,
}

/// Opens the window and runs until it is closed.
pub fn run(opts: StartOptions) -> anyhow::Result<()> {
    let settings = tabby_core::settings::Settings::load();
    desktop::select_backend(settings.native_wayland, settings.window, settings.maximized);
    let ui = MainWindow::new()?;
    icons::install(&ui);
    let app = app::App::start(&ui, settings, opts)?;
    ui.run()?;
    app.borrow_mut().shutdown();
    Ok(())
}
