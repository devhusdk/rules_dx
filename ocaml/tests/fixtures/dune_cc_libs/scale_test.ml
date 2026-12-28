let () =
  let got = Weighing.show 3 in
  if got <> "3205 g" then (prerr_endline got; exit 1)
