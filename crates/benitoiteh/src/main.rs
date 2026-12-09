//! CLI の入口に終了状態の決定を委ねる（設計書 05-01「Exit status」）。

fn main() -> std::process::ExitCode {
    benitoiteh::cli::main()
}
