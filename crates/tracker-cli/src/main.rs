use clap::Parser;
use tracker_cli::{init_logging, Args};

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    init_logging(args.verbose);
    tracker_cli::run(&args)
}
