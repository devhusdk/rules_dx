let () =
  Compmisc.init_path ();
  let _, value =
    Env.lookup_value ~loc:Location.none (Longident.Lident "succ")
      (Compmisc.initial_env ())
  in
  Format.printf "let succ_type = %S@." (Format.asprintf "%a" Printtyp.type_scheme value.val_type)
