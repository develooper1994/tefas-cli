fn main() -> anyhow::Result<()> {
    tefas_cli::run_from_args(std::env::args_os())
}
