fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(rabbit_droid::main_cli(args));
}
