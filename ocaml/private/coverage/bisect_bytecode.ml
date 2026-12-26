let ( / ) = Filename.concat

let fail fmt = Printf.ksprintf (fun message -> prerr_endline ("bisect_bytecode: " ^ message); exit 1) fmt

type settings = {
  dllpaths: string list;
  sources: string;
  toolchain: string;
  work: string;
}

type library = {
  name: string;
  dir: string;
  files: string list;
  deps: library list;
}

let read path = In_channel.with_open_bin path In_channel.input_all

let write path text = Out_channel.with_open_bin path (fun channel -> output_string channel text)

let tool settings name =
  let path = settings.toolchain / "bin" / name in
  if Sys.win32 then path ^ ".exe" else path

let absolute path = if Filename.is_relative path then Sys.getcwd () / path else path

let run ?stdout program args =
  let channel = Option.map (fun path -> Unix.openfile path Unix.[O_CREAT; O_TRUNC; O_WRONLY] 0o644) stdout in
  let command = Array.of_list (program :: args) in
  let pid =
    Unix.create_process (absolute program) command Unix.stdin (Option.value channel ~default: Unix.stdout) Unix.stderr
  in
  let _, status = Unix.waitpid [] pid in
  Option.iter Unix.close channel;
  match status with
  | Unix.WEXITED 0 -> ()
  | Unix.WEXITED code | Unix.WSIGNALED code | Unix.WSTOPPED code -> fail "%s failed with code %d" program code

let run_with_file settings program ?stdout args =
  let response = settings.work / "args" in
  write response (String.concat "\n" args ^ "\n");
  run ?stdout (tool settings program) ["-args"; response]

let run_bytecode settings program ?stdout args = run ?stdout (tool settings "ocamlrun") (program :: args)

let run_bytecode_in settings dir program args =
  let runtime = absolute (tool settings "ocamlrun") in
  let program = absolute program in
  let cwd = Sys.getcwd () in
  Sys.chdir dir;
  run runtime (program :: args);
  Sys.chdir cwd

let module_name file = String.capitalize_ascii (Filename.remove_extension (Filename.basename file))

let has_extension extensions file = List.mem (Filename.extension file) extensions

let is_source = has_extension [".ml"; ".mli"]

let rec closure libraries =
  List.fold_left
    (fun seen library ->
      List.fold_left
        (fun seen dep -> if List.memq dep seen then seen else seen @ [dep])
        seen
        (closure library.deps @ [library])
    )
    []
    libraries

let include_flags settings libraries =
  let compiler_libs = settings.toolchain / "lib" / "ocaml" / "compiler-libs" in
  List.concat_map (fun dir -> ["-I"; dir]) (compiler_libs :: List.map (fun library -> library.dir) (closure libraries))

let fresh_dir settings name =
  let dir = settings.work / name in
  Sys.mkdir dir 0o755;
  dir

let generate settings dir =
  Array.iter
    (fun file ->
      let program = match Filename.extension file with ".mll" -> Some "ocamllex" | ".mly" -> Some "ocamlyacc" | _ -> None in
      Option.iter
        (fun program ->
          run (tool settings program) ["-q"; dir / file];
          Sys.remove (dir / file)
        )
        program
    )
    (Sys.readdir dir)

let stage settings name from =
  let dir = fresh_dir settings name in
  Array.iter
    (fun file -> if has_extension [".ml"; ".mli"; ".mll"; ".mly"] file then write (dir / file) (read (settings.sources / from / file)))
    (Sys.readdir (settings.sources / from));
  generate settings dir;
  dir

let sources dir = List.sort String.compare (List.filter is_source (Array.to_list (Sys.readdir dir)))

let sorted settings flags files =
  let out = settings.work / "sorted" in
  run_with_file settings "ocamldep" ~stdout: out ((flags @ ["-sort"; "-one-line"]) @ files);
  List.filter ((<>) "") (String.split_on_char ' ' (String.map (function '\n' | '\r' -> ' ' | c -> c) (read out)))

let quiet = ["-w"; "-a"]

let wrap settings name dir =
  let files = sources dir in
  let modules = List.sort_uniq String.compare (List.map module_name files) in
  let main = String.capitalize_ascii name in
  match modules with
  | [only] when only = main -> ([], [], files)
  | _ ->
    let alias = if List.mem main modules then name ^ "__" else name in
    let inner = List.filter ((<>) main) modules in
    let line inner = Printf.sprintf "module %s = %s__%s\n" inner main inner in
    let renamed file =
      if module_name file = main then file
      else
        begin
          let target = name ^ "__" ^ module_name file ^ Filename.extension file in
          Sys.rename (dir / file) (dir / target);
          target
        end
    in
    let files = List.map renamed files in
    let alias_file = dir / (alias ^ ".ml") in
    write alias_file (String.concat "" (List.map line inner));
    run (tool settings "ocamlc") (quiet @ ["-no-alias-deps"; "-c"; alias_file]);
    ([dir / (alias ^ ".cmo")], [(alias_file, String.capitalize_ascii alias)], files)

let compile settings ?(opens = []) ?(wrapped = true) ?(main = false) ~deps name dir =
  let units, aliases, files = if wrapped then wrap settings name dir else ([], [], sources dir) in
  let open_flags = List.concat_map (fun name -> ["-open"; name]) (opens @ List.map snd aliases) in
  let maps = List.concat_map (fun (file, _) -> ["-map"; file]) aliases in
  let files = sorted settings (maps @ open_flags) (List.map (fun file -> dir / file) files) in
  let archive = dir / (name ^ ".cma") in
  run_with_file
    settings
    "ocamlc"
    (
      quiet @
      include_flags settings deps @
      ["-I"; dir] @
      open_flags @
      (if main then ["-linkall"] else []) @
      ["-a"; "-o"; archive] @ units @ files
    );
  {name; dir; files = [archive]; deps}

let link settings ?(linkall = false) ~deps output =
  let libraries = closure deps in
  run_with_file
    settings
    "ocamlc"
    (
      quiet @
      include_flags settings deps @
      (if linkall then ["-linkall"] else []) @
      ["-without-runtime"; "-I"; settings.toolchain / "lib" / "ocaml" / "stublibs"; "-o"; output] @
      List.concat_map (fun path -> ["-dllpath"; path]) settings.dllpaths @
      List.concat_map (fun library -> library.files) libraries
    )

let program settings ?opens ?(linkall = false) ~deps name dir =
  let main = compile settings ?opens ~wrapped: false ~main: true ~deps name dir in
  let output = settings.work / (name ^ ".bc") in
  link settings ~linkall ~deps: (deps @ [main]) output;
  output

let preprocess settings program args dir selected =
  let out = settings.work / "preprocessed" in
  List.iter
    (fun file ->
      if selected file then
        begin
          run_bytecode settings program ~stdout: out (args @ [dir / file]);
          write (dir / file) (read out)
        end
    )
    (sources dir)

let rewrite settings driver dir =
  preprocess settings driver [] dir (has_extension [".ml"])

let library settings ?opens ?wrapped ~deps name from =
  compile settings ?opens ?wrapped ~deps name (stage settings name from)

let compiler_common settings =
  let lib = settings.toolchain / "lib" / "ocaml" / "compiler-libs" in
    {name = "compiler_libs"; dir = lib; files = [lib / "ocamlcommon.cma"]; deps = []}

let compiler_bytecomp common =
  {common with name = "compiler_bytecomp"; files = [common.dir / "ocamlbytecomp.cma"]; deps = [common]}

let ppxlib settings common =
  let src = "ocaml-compiler-libs" / "src" in
  let read_cma = library settings ~deps: [common; compiler_bytecomp common] "read_cma" (src / "read_cma") in
  let generated name generator args =
    let dir = fresh_dir settings name in
    run_bytecode settings generator (args @ ["-o"; dir / (name ^ ".ml")]);
    compile settings ~deps: [common] name dir
  in
  let archive_gen = program settings ~deps: [read_cma] "gen" (stage settings "gen" (src / "gen")) in
  let shadow_gen = program settings ~deps: [read_cma] "shadow_gen" (stage settings "shadow_gen" (src / "shadow" / "gen")) in
  let ocaml_common = generated "ocaml_common" archive_gen ["-archive"; common.dir / "ocamlcommon.cma"] in
  let shadow = generated "ocaml_shadow" shadow_gen ["-dir"; common.dir] in
  let version = Scanf.sscanf Sys.ocaml_version "%u.%u" (fun major minor -> Printf.sprintf "%u%02u" major minor) in
  let astlib_pp = program settings ~deps: [] "astlib_pp" (stage settings "astlib_pp" ("ppxlib" / "astlib" / "pp")) in
  let astlib_dir = stage settings "astlib" ("ppxlib" / "astlib") in
  preprocess settings astlib_pp [version] astlib_dir (fun _ -> true);
  let astlib = compile settings ~deps: [ocaml_common; common] "astlib" astlib_dir in
  let supported = library settings ~deps: [] "supported_version" ("ppxlib" / "ast" / "supported_version") in
  let ast_pp = program settings ~deps: [supported] "ast_pp" (stage settings "ast_pp" ("ppxlib" / "ast" / "pp")) in
  let ast_dir = stage settings "ppxlib_ast" ("ppxlib" / "ast") in
  preprocess settings ast_pp [Sys.ocaml_version] ast_dir (fun file -> module_name file = "Versions");
  let ast_source = settings.work / "ast.ml" in
  write ast_source (read (ast_dir / "ast.ml"));
  let ast = compile settings ~deps: [astlib] "ppxlib_ast" ast_dir in
  let sexplib0 = library settings ~deps: [] "sexplib0" ("sexplib0" / "src") in
  let stdppx = library settings ~deps: [sexplib0] "stdppx" ("ppxlib" / "stdppx") in
  let builtins = library settings ~deps: [] "ppxlib_traverse_builtins" ("ppxlib" / "traverse_builtins") in
  let print_diff = library settings ~deps: [] "ppxlib_print_diff" ("ppxlib" / "print-diff") in
  let derivers = library settings ~deps: [] "ppx_derivers" ("ppx_derivers" / "src") in
  let dir = stage settings "ppxlib" ("ppxlib" / "src") in
  List.iter
    (fun kind ->
      let name = "gen_ast_" ^ kind in
      let gen_dir = stage settings name ("ppxlib" / "src" / "gen") in
      List.iter
        (fun file -> if String.starts_with ~prefix: "gen_ast_" file && module_name file <> String.capitalize_ascii name then Sys.remove (gen_dir / file))
        (sources gen_dir);
      let generator = program settings ~deps: [ast; astlib; builtins; stdppx] name gen_dir in
      run_bytecode_in settings dir generator [absolute ast_source]
    )
    ["builder"; "pattern"];
  let ppxlib = compile settings ~deps: [ast; shadow; astlib; print_diff; derivers; builtins; stdppx; sexplib0; common] "ppxlib" dir in
    (ppxlib, builtins, stdppx, shadow)

let standalone settings ~deps name =
  let dir = fresh_dir settings name in
  write (dir / (name ^ ".ml")) "let () = Ppxlib.Driver.standalone ()\n";
  program settings ~linkall: true ~deps name dir

let bisect = "bisect_ppx" / "src"

let bisect_common settings = library settings ~deps: [] "bisect_common" (bisect / "common")

let driver settings output =
  let common = compiler_common settings in
  let ppxlib, builtins, stdppx, shadow = ppxlib settings common in
  let lifters = library settings ~deps: [ppxlib; builtins; stdppx] "ppxlib_metaquot_lifters" ("ppxlib" / "metaquot_lifters") in
  let metaquot = library settings ~deps: [ppxlib; builtins; lifters] "ppxlib_metaquot" ("ppxlib" / "metaquot") in
  let metaquot_driver = standalone settings ~deps: [metaquot] "metaquot_driver" in
  let dir = stage settings "bisect_ppx" (bisect / "ppx") in
  rewrite settings metaquot_driver dir;
  let str = settings.toolchain / "lib" / "ocaml" / "str" in
  let str = {name = "str"; dir = str; files = [str / "str.cma"]; deps = []} in
  let instrumenter = compile settings ~opens: ["Ocaml_shadow"] ~deps: [bisect_common settings; ppxlib; shadow; str] "bisect_ppx" dir in
  let main = compile settings ~wrapped: false ~main: true ~deps: [instrumenter; ppxlib] "driver" (stage settings "driver" (bisect / "driver")) in
  link settings ~linkall: true ~deps: [main] output

let assets settings =
  let vendor = bisect / "vendor" / "highlight.js" / "highlight.pack.js" in
  let quoted name tag file = Printf.sprintf "let %s = {%s|%s|%s}\n" name tag (read (settings.sources / file)) tag in
  quoted "css" "css" (bisect / "report" / "coverage.css") ^
  quoted "js" "js" (bisect / "report" / "coverage.js") ^
  quoted "highlight_js" "js" vendor

let report settings output =
  let unix = settings.toolchain / "lib" / "ocaml" / "unix" in
  let unix = {name = "unix"; dir = unix; files = [unix / "unix.cma"]; deps = []} in
  let cmdliner = library settings ~wrapped: false ~deps: [] "cmdliner" ("cmdliner" / "src") in
  let dir = stage settings "report" (bisect / "report") in
  write (dir / "assets.ml") (assets settings);
  let main = compile settings ~wrapped: false ~main: true ~deps: [bisect_common settings; cmdliner; unix] "report" dir in
  link settings ~deps: [main] output

let rec remove path =
  if Sys.file_exists path then
    if Sys.is_directory path then
      begin
        Array.iter (fun entry -> remove (path / entry)) (Sys.readdir path);
        Sys.rmdir path
      end
    else Sys.remove path

let () =
  match Array.to_list Sys.argv with
  | _ :: target :: sources :: toolchain :: output :: dllpaths ->
    let work = output ^ ".work" in
    remove work;
    Sys.mkdir work 0o755;
    let settings = {dllpaths; sources; toolchain; work} in
    let build =
      match target with "driver" -> driver | "report" -> report | _ -> fail "unknown target %s" target
    in
    build settings output;
    remove work
  | _ -> fail "usage: bisect_bytecode driver|report SOURCES TOOLCHAIN OUTPUT DLLPATH..."
