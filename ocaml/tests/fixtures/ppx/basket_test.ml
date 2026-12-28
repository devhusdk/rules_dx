let check name wanted (kept, added) =
  if (kept, added) <> (wanted, "ppx_added") then
    (
      prerr_endline ("unexpected values in " ^ name ^ ": " ^ kept ^ " " ^ added);
      exit 1
    )

let () =
  check "Basket" "source" (Basket.kept, Basket.added);
  check "Bag" "bag" (Bag.kept, Bag.added)
