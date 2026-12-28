module Item = Item

let cheapest () =
  List.fold_left
    (fun best item -> if Item.price item < Item.price best then item else best)
    (List.hd Shelf.items)
    Shelf.items
