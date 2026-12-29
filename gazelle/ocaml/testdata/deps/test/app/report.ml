module G = Greet

let print (shape : Shape.t) = Printf.printf "%s %d %.0f" (G.hello "dx") shape.w (Unix.time ())
