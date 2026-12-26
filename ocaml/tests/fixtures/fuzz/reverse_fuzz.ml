let reverse = List.rev

let () =
  Crowbar.add_test
    ~name: "reverse twice"
    (
      let open !Crowbar in
        [list int]
    )
    (fun l -> Crowbar.check_eq (reverse (reverse l)) l)
