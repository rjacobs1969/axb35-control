fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = axb35_control_lib::cli::run(&args) {
        std::process::exit(code);
    }
    axb35_control_lib::run()
}
