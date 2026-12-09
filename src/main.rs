mod adb;
mod avd;
mod cli;
mod engine;
mod error;
mod grpc;
mod ini;
mod procstat;
mod sdk;
mod session;
mod shm;
mod ui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("help" | "--help" | "-h") => {
            print!("{}", cli::HELP);
            0
        }
        Some("--version" | "-V") => {
            println!("rabbit-droid {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("run" | "ui") => match cli::run_window(&args[1..]) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("erro: {e}");
                1
            }
        },
        Some(cmd) => match cli::run(cmd, &args[1..]) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("erro: {e}");
                1
            }
        },
        None => match ui::run(None) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("erro: {e}");
                1
            }
        },
    };
    std::process::exit(code);
}
