let () =
  let added = ref "" and out = ref "" and source = ref "" and dump = ref false in
  Arg.parse
    [("-add", Arg.Set_string added, "");
    ("-o", Arg.Set_string out, "");
    ("-impl", Arg.Set_string source, "");
    ("--dump-ast", Arg.Set dump, "");
    ]
    (fun extra -> raise (Arg.Bad extra))
    "";
  if not !dump then failwith "run without --dump-ast";
  let text = In_channel.with_open_bin !source In_channel.input_all in
  Out_channel.with_open_bin !out (fun channel ->
    Printf.fprintf channel "%slet added = %S\n" text !added
  )
