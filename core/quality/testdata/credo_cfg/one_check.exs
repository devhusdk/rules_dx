%{
  configs: [
    %{
      name: "default",
      files: %{
        included: ["lib/"],
        excluded: ["matrix/credo_root_one_check/excluded/"]
      },
      requires: [],
      checks: %{enabled: [{Credo.Check.Warning.IoInspect, []}]}
    }
  ]
}
