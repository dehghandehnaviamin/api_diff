use api_diff::cli::Cli;
use clap::Parser;

fn main() {
    let cli = Cli::parse();

    let filter = if cli.behavior.quiet {
        "api_diff=error"
    } else if cli.behavior.verbose {
        "api_diff=debug"
    } else {
        "api_diff=info"
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();

    let code = match api_diff::run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            2
        }
    };

    std::process::exit(code);
}
