let is_ready flag = if flag then true else false

let is_empty xs = List.length xs = 0

let counter = ref 0

let () = print_endline "dirty"
;;
print_endline "toplevel"
