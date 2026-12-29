module Driver = struct
  let rewriters = ref []
  let register rewriter = rewriters := rewriter :: !rewriters

  let standalone () =
    let out = ref "" and source = ref "" in
    Arg.parse
      [("--dump-ast", Arg.Unit ignore, "");
      ("-o", Arg.Set_string out, "");
      ("-impl", Arg.Set_string source, "")]
      (fun extra -> raise (Arg.Bad extra))
      "";
    let text = In_channel.with_open_bin !source In_channel.input_all in
    Out_channel.with_open_bin !out (fun channel ->
      Out_channel.output_string
        channel
        (List.fold_left (fun text rewrite -> rewrite text) text !rewriters)
    )
end
