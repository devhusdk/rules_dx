use dx_subcommand::main;

main!(run, "hasher", exit_code);

fn exit_code(args: &[String]) -> i32 {
    i32::from(args.is_empty())
}
