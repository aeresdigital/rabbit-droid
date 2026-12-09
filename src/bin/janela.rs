//! Rabbit Droid sem console. No Windows é o executável do atalho do menu Iniciar: abrir o
//! `rabbit-droid.exe` por ali mostraria uma janela de terminal vazia ao lado do app.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(non_snake_case)]

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rabbit_droid::main_janela(args));
}
