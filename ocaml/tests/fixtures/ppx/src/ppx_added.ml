let () =
  Ppxlib.Driver.register (fun text -> text ^ "let added = \"ppx_added\"\n")
