let () =
  let added = ref "" and out = ref "" and source = ref "" in
  Arg.parse
    [
      ("-add", Arg.Set_string added, "");
      ("-o", Arg.Set_string out, "");
      ("-impl", Arg.Set_string source, "");
    ]
    (fun extra -> raise (Arg.Bad extra))
    "";
  let text = In_channel.with_open_bin !source In_channel.input_all in
  Out_channel.with_open_bin !out (fun channel ->
      Printf.fprintf channel "%slet added = %S\n" text !added)
