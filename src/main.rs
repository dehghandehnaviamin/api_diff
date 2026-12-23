use clap::Parser;
use specquake::cli::Cli;

fn main() {
    let cli = Cli::parse();

    let filter = if cli.behavior.quiet {
        "specquake=error"
    } else if cli.behavior.verbose {
        "specquake=debug"
    } else {
        "specquake=info"
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();

    let code = match specquake::run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            2
        }
    };

    std::process::exit(code);
}
