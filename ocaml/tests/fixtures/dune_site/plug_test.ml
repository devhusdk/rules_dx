let failure name =
  match Plug.load name with
  | () -> "loaded"
  | exception error -> Printexc.to_string error

let contains text part =
  let last = String.length text - String.length part in
  let rec from i =
    i <= last && (String.sub text i (String.length part) = part || from (i + 1))
  in
  from 0

let write_meta root =
  let package = Filename.concat root "sound" in
  Sys.mkdir package 0o755;
  let meta = open_out (Filename.concat package "META") in
  output_string
    meta
    "plugin(byte) = \"sound.cma\"\nplugin(native) = \"sound.cmxs\"\n";
  close_out meta

let () =
  let root = Filename.temp_dir "plug" "" in
  write_meta root;
  Unix.putenv "OCAMLPATH" root;
  assert (Plug.directories = []);
  assert (Plug.found () = []);
  assert (not (Plug.available "missing"));
  assert (contains (failure "missing") "\"missing\" can't be found");
  assert (
    contains
      (failure "sound")
      "this program was built without support for dune plugins that load at \
       run time"
  )
