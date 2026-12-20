use ricebale::{
    config::Settings,
    ui::{RicebaleApp, app_icon},
};
use std::{env, path::PathBuf, process::ExitCode, time::Instant};

const HELP: &str = "RiceBale — a lightweight riceable archive manager

USAGE
  ricebale [ARCHIVE]
  ricebale --help | --version

RICEBOWL
  Export RICEBOWL_RICE=<windows10|luna|macos> to pick a skin. Without it the
  skin follows the active RiceBowl rice. RICEBOWL_COLOR_SCHEME=prefer-dark turns
  on the dark appearance while it is set to Automatic.
  Settings: ~/.config/ricebale/config.toml
";

fn main() -> ExitCode {
    let started_at = Instant::now();
    let bench = env::var_os("RICEBALE_BENCH_FIRST_FRAME").is_some_and(|v| v == "1");
    let mut file = None;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!("RiceBale {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            other if other.starts_with("--") => {
                eprintln!("ricebale: unknown option {other}");
                return ExitCode::FAILURE;
            }
            path => {
                if file.is_none() {
                    file = Some(PathBuf::from(path));
                }
            }
        }
    }
    let settings = Settings::load();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("RiceBale")
        .with_inner_size([1000.0, 700.0])
        .with_min_inner_size([560.0, 380.0])
        .with_app_id("ricebale");
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        "RiceBale",
        options,
        Box::new(move |cc| {
            let mut app = RicebaleApp::new(&cc.egui_ctx, settings, file);
            if bench {
                app.enable_first_frame_bench(started_at);
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ricebale: GUI startup failed: {error}");
            ExitCode::FAILURE
        }
    }
}
