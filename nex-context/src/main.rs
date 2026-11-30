//! The `nex-context` program (see `cli.rs`).

fn main() -> std::process::ExitCode {
    nex_context::cli::run(std::env::args().skip(1).collect())
}
