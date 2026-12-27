#[cfg(test)]
mod tests {
    #[test]
    fn a_warning_names_its_source_below_the_workspace() {
        let log = dx_testing::read(&dx_testing::env_rlocation("DX_ELIXIRC_LOG"));
        let lib = "erlang/tests/fixtures/elixirc_warning/lib";
        for line in [
            format!("warning: compiled in {lib}"),
            "warning: variable \"unused\" is unused (if the variable is not meant to be used, prefix it with an underscore)".to_owned(),
            format!("\u{2514}\u{2500} {lib}/dx_elixirc_warns.ex:7:5: DxElixircWarns.run/1"),
            "warning: function helper/0 is unused".to_owned(),
            format!("\u{2514}\u{2500} {lib}/dx_elixirc_warns.ex:11:8: DxElixircWarns (module)"),
        ] {
            assert!(log.lines().any(|found| found.trim() == line), "{line}\n{log}");
        }
    }
}
