use dx_subcommand::main;

main!(
    run,
    "api_spec_preflight",
    api_spec_codegen::preflight::run_process
);
