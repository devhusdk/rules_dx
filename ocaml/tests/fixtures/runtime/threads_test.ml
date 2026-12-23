let () =
  let channel = Event.new_channel () in
  let sender =
    Thread.create (fun () -> Event.sync (Event.send channel "ping")) ()
  in
  let message = Event.sync (Event.receive channel) in
  Thread.join sender;
  if message <> "ping" then
    (
      prerr_endline ("unexpected message: " ^ message);
      exit 1
    )
