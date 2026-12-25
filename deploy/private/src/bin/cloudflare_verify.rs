use dx_subcommand::main;

main!(
    run_named,
    "cloudflare_verify",
    dx_deploy_tools::cloudflare_pages_verify_main
);
