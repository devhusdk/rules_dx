external add_one : (int [@untagged]) -> (int [@untagged]) = "greet_unavailable_in_bytecode" "greet_add_one"
[@@noalloc]

let two = add_one 1
