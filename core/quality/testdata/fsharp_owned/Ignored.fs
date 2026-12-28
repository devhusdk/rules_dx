module Fixtures.FsharpOwned.Ignored

let reported value =
    match value with
    | Some number -> number

#nowarn "25" // the plugin needs it

let hushed value =
    match value with
    | true -> 1
