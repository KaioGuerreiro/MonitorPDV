#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod platform;
mod theme;
mod ui;
mod updater;

use winit::event_loop::EventLoop;

fn main() {
    let test_startup = std::env::args().any(|a| a == "--test-startup");
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .try_init();

    #[cfg(windows)]
    let _single_instance = if !test_startup {
        match platform::SingleInstanceGuard::acquire() {
            Some(g) => Some(g),
            None => {
                log::info!("Outra instância do MonitorPDV já está em execução.");
                return;
            }
        }
    } else {
        None
    };

    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("Erro ao iniciar event loop: {e}");
            std::process::exit(1);
        }
    };

    let mut app = match app::MonitorPdvApp::new(test_startup) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Erro ao inicializar MonitorPDV: {e}");
            std::process::exit(1);
        }
    };

    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("Erro no loop principal: {e}");
        std::process::exit(1);
    }

    std::process::exit(app.exit_code());
}
