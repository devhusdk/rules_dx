open Basket

let () =
  let item = {Item.item = Store.cheapest (); count = 4} in
  assert (Store.Item.name item.item = "pen");
  assert (Total.of_items [item] = 12);
  match Total.of_items [] with
  | _ -> assert false
  | exception error ->
    assert (Printexc.to_string error = "Basket__Total.Empty")
