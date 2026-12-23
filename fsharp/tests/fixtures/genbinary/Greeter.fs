module Greeter

type internal Name = { Value: string }

type System.String with
    member internal this.ToName() = { Value = this }

let internal greet name = "hello " + name.Value
