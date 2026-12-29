let () =
  if Report.report 21 <> 21 then
    (
      prerr_endline "the module behind the signature returned the wrong number";
      exit 1
    )
