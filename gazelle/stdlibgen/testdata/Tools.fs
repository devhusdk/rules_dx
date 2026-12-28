namespace Microsoft.FSharp.Sample

module Outer =
    module Inner =
        let one = 1

    let two = 2

type Box = { Width: int }

[<CompilationRepresentation(CompilationRepresentationFlags.ModuleSuffix)>]
module BoxModule =
    let width box = box.Width

module internal Secret =
    let three = 3
