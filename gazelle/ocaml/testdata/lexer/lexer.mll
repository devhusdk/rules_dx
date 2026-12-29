{
open Token

let name = "}"
}

let digit = ['0'-'9']

rule token = parse
  | ' ' { token lexbuf }
  | digit+ as text { Int (int_of_string text) }
  | '{' (* } *) { skip lexbuf }
  | '+' { Plus }
  | eof { End }

and skip = parse
  | '}' { token lexbuf }

{
let next = token
}
