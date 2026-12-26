use dx_subcommand::main;

main!(
    run_os,
    "codegen_shard_writer",
    codegen_shard::writer::run_process
);
