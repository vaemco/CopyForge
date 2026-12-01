#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod robocopy;
mod ui;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use ui::app::CopyForgeApp;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            let is_dark = !matches!(
                std::env::var("COPYFORGE_THEME").as_deref(),
                Ok("light") | Ok("Light") | Ok("LIGHT")
            );
            let initial_mode = if is_dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            Theme::change(initial_mode, None, cx);

            let bounds = Bounds::centered(None, size(px(1340.), px(860.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("CopyForge".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| CopyForgeApp::new(is_dark, window, cx))
            })
            .expect("Failed to open CopyForge window");
        });
}
