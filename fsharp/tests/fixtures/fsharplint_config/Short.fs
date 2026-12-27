module Short

type ExampleInterface =
    abstract member Print: unit -> unit

let first (values: int list) = List.head values
