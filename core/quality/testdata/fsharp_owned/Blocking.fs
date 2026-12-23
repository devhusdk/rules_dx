module Blocking

let wait (work: Async<int>) : int = Async.RunSynchronously work
