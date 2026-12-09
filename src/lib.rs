//! Rabbit Droid: simulador Android leve, com janela nativa sobre o engine headless do Android Emulator.
//!
//! Dois executáveis usam esta biblioteca: `rabbit-droid` (linha de comando e janela) e `RabbitDroid`
//! (só a janela, sem console, para o atalho do menu Iniciar no Windows).

mod adb;
mod avd;
mod cli;
mod engine;
mod error;
mod grpc;
mod ini;
mod plataforma;
mod procstat;
mod sdk;
mod session;
mod shm;
mod ui;

fn codigo(r: error::Result<()>) -> i32 {
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("erro: {e}");
            1
        }
    }
}

/// `rabbit-droid [comando] [argumentos]`. Devolve o código de saída do processo.
pub fn main_cli(args: Vec<String>) -> i32 {
    plataforma::preparar_processo();
    match args.first().map(String::as_str) {
        Some("help" | "--help" | "-h") => {
            print!("{}", cli::HELP);
            0
        }
        Some("--version" | "-V") => {
            println!("rabbit-droid {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("run" | "ui") => codigo(cli::run_window(&args[1..])),
        Some(cmd) => codigo(cli::run(cmd, &args[1..])),
        None => codigo(ui::run(None)),
    }
}

/// Só a janela: a lista de dispositivos, ou `run <avd> [opções]` para abrir um dispositivo.
/// Sem console para mostrar erros, eles aparecem numa caixa de diálogo.
pub fn main_janela(args: Vec<String>) -> i32 {
    plataforma::preparar_processo();
    let r = match args.first().map(String::as_str) {
        Some("run" | "ui") => cli::run_window(&args[1..]),
        _ => ui::run(None),
    };
    if let Err(e) = &r {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Rabbit Droid")
            .set_description(format!("Não foi possível abrir o Rabbit Droid.\n\n{e}"))
            .show();
    }
    codigo(r)
}
