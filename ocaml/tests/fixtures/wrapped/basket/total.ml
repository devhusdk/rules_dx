exception Empty

let of_items = function
  | [] -> raise Empty
  | items -> List.fold_left (fun sum item -> sum + Item.cost item) 0 items
