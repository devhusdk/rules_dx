module Acme.ParserTests

open NUnit.Framework

[<Test>]
let parses () = Assert.That(Acme.Parser.one, Is.EqualTo 1)
