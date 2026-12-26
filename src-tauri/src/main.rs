// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Claude Code runs this program for its hook and status line.
    if !yado_notch_lib::claude_cli() {
        yado_notch_lib::run()
    }
}
