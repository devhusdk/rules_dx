let measuring = Sys.getenv_opt "DX_BENCH" = Some "1"

let samples = if measuring then 10 else 1

let quoted s =
  let b = Buffer.create (String.length s + 2) in
  Buffer.add_char b '"';
  String.iter
    (function
      | '"' -> Buffer.add_string b "\\\""
      | '\\' -> Buffer.add_string b "\\\\"
      | c -> Buffer.add_char b c
    )
    s;
  Buffer.add_char b '"';
  Buffer.contents b

let measure iterations f =
  if measuring then f ();
  Array.init samples (fun _ ->
    let start = Unix.gettimeofday () in
    for _ = 1 to iterations do
      f ()
    done;
    (Unix.gettimeofday () -. start) *. 1e9 /. float_of_int iterations
  )

let stats xs =
  let n = float_of_int (Array.length xs) in
  let mean = Array.fold_left (+.) 0. xs /. n in
  let var =
    Array.fold_left (fun a x -> a +. ((x -. mean) *. (x -. mean))) 0. xs /. n
  in
    (mean, sqrt var)

let run ?(iterations = 1000) jobs =
  let iterations = if measuring then iterations else 1 in
  let results =
    List.map
      (fun (name, f) ->
        let mean, stddev = stats (measure iterations f) in
        Printf.printf "%s: %.17g ns/iter\n%!" name mean;
        Printf.sprintf "{\"name\":%s,\"unit\":\"ns/iter\",\"mean\":%.17g,\"stddev\":%.17g,\"iterations\":%d}" (quoted name) mean stddev (iterations * samples)
      )
      jobs
  in
  let dir =
    match Sys.getenv_opt "TEST_UNDECLARED_OUTPUTS_DIR" with
    | Some d -> d
    | None -> "."
  in
  let oc = open_out (Filename.concat dir "dx-bench.json") in
  output_string
    oc
    (
      "{\"schema\":\"dx-bench/v1\",\"results\":[" ^
      String.concat "," results ^ "]}\n"
    );
  close_out oc
