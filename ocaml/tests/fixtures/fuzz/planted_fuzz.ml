let () =
  Crowbar.add_test
    ~name: "planted crash"
    (
      let open !Crowbar in
        [list int]
    )
    (fun l -> Crowbar.check (List.length l < 3))
