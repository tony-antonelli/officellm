#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = officellm_lib::cli::run(&args) {
        std::process::exit(code);
    }
    officellm_lib::run()
}
