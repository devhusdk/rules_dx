type t = {item: Store.Item.t; count: int}

let cost {item; count} = Store.Item.price item * count
