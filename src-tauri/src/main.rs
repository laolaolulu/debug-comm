// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// 启动桌面应用入口。
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mqtt-broker")) {
        return broker::run();
    }
    debug_com_lib::run()
}

mod broker;
