let remap = Location.rewrite_absolute_path

let magic_offset text =
  let magic = Config.cmt_magic_number in
  let length = String.length magic in
  let rec find from =
    if String.sub text from length = magic then from else find (from + 1)
  in
  find 0

let rewrite file =
  let cmt = Cmt_format.read_cmt file in
  let paths = cmt.Cmt_format.cmt_loadpath in
  let cmt =
    { cmt with
      Cmt_format.cmt_args = Array.map remap cmt.Cmt_format.cmt_args
    ; cmt_loadpath =
        { Load_path.visible = List.map remap paths.Load_path.visible
        ; hidden = List.map remap paths.Load_path.hidden
        }
    }
  in
  let text = In_channel.with_open_bin file In_channel.input_all in
  let interface = String.sub text 0 (magic_offset text) in
  Out_channel.with_open_bin file (fun channel ->
    output_string channel interface;
    output_string channel Config.cmt_magic_number;
    Compression.output_value channel (cmt : Cmt_format.cmt_infos))

let () =
  In_channel.with_open_text Sys.argv.(1) In_channel.input_lines
  |> List.iter rewrite
