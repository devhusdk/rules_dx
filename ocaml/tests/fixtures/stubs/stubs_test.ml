let () =
  if Stubs.add_one 41 <> 42 || Stubs.twice 21 <> 42 then
    (
      prerr_endline "the C stub returned the wrong number";
      exit 1
    )
