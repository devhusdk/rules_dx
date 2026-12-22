external library_default : unit -> string = "%standard_library_default"

let () =
  if library_default () <> "/dx/root/lib/ocaml" then
    (
      prerr_endline ("the link recorded " ^ library_default ());
      exit 1
    )
