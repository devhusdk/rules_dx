external add_one : (int [@untagged]) -> (int [@untagged]) = "again_unavailable_in_bytecode" "again_add_one"
[@@noalloc]

let two = add_one 1
