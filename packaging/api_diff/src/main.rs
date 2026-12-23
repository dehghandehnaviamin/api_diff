use clap::Parser;

fn main() {
    eprintln!("api_diff is now called specquake. To get updates: cargo install specquake");
    let code = specquake::run(specquake::cli::Cli::parse()).unwrap_or_else(|error| {
        eprintln!("error: {error}");
        2
    });
    std::process::exit(code);
}
