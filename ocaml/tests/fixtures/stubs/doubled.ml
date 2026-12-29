type t = int

external double : t -> int = "dx_stubs_doubled"

let two = double 1
