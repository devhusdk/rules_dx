let reported () =
  let reported_value = 1 in
  42

(* the plugin needs it *)
[@@@ocaml.warning "-26"]

let hushed () =
  let hushed_value = 1 in
  42
