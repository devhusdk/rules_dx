let () =
  let got = Printf.sprintf "%s %d" (Greet.hello "dune") (Doubled.two :> int) in
  if got <> "HELLO DUNE! 2" then (prerr_endline got; exit 1)
