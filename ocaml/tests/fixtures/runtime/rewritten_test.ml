let () =
  if (Rewritten.kept, Rewritten.added) <> ("source", "rewriter") then
    (
      prerr_endline
        ("unexpected values: " ^ Rewritten.kept ^ " " ^ Rewritten.added);
      exit 1
    )
