#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    ibr_proxy_lib::run()
}
