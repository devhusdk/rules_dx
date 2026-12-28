let () =
  if Capped.capped 50 <> 42 || Capped.capped 7 <> 7 then
    (
      prerr_endline "the C stub returned the wrong number";
      exit 1
    )
