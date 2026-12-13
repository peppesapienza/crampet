//! `crampet`.

use std::process::ExitCode;

fn main() -> ExitCode {
    crampet_cli::logging::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    let code = runtime.block_on(crampet_cli::main(&args));
    ExitCode::from(code)
}
