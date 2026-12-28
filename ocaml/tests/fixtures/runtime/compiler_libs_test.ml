let () =
  let parsed = Parse.expression (Lexing.from_string "( 1+  x )") in
  let printed = Pprintast.string_of_expression parsed in
  if printed <> "1 + x" then
    (
      prerr_endline ("unexpected expression: " ^ printed);
      exit 1
    )
