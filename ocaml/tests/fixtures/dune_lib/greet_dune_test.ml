let () =
  let got = Parting.twice "dune" in
  if got <> "HELLO DUNE! 42, HELLO DUNE! 42" then (prerr_endline got; exit 1)
