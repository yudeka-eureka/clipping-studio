// Release builds on Windows use the GUI subsystem so no console window opens behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = clipping_studio_lib::run_headless(&args) {
        std::process::exit(code);
    }
    clipping_studio_lib::run()
}
