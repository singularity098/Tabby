//! Tabby on the desktop: a Slint window over `tabby-core`'s session.

mod app;
mod desktop;
mod draw;
mod icons;
mod pills;
mod single;
mod update;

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
    let dir = tabby_core::settings::config_dir();
    if let Some(dir) = dir.as_deref().filter(|_| settings.single_instance) {
        if single::hand_over(dir, opts.open.as_slice()) {
            return Ok(());
        }
    }
    desktop::select_backend(settings.native_wayland, settings.window, settings.maximized);
    let ui = MainWindow::new()?;
    icons::install(&ui);
    let app = app::App::start(&ui, settings, opts)?;
    // Later starts hand their file to this window.
    let _listening = {
        use slint::ComponentHandle;
        let weak = std::rc::Rc::downgrade(&app);
        let window = ui.as_weak();
        single::on_open(move |paths| {
            let (Some(app), Some(ui)) = (weak.upgrade(), window.upgrade()) else {
                return;
            };
            single::raise(ui.window());
            let Ok(mut a) = app.try_borrow_mut() else {
                return;
            };
            for p in paths {
                a.open_external(&p);
            }
        });
        dir.as_deref().and_then(single::listen)
    };
    ui.run()?;
    app.borrow_mut().shutdown();
    Ok(())
}
