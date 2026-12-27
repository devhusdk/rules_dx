module Demo.Report

// Serilog.Log was used here.
let name = "Polly.Policy"

let settings () = Newtonsoft.Json.JsonSerializerSettings()

let empty () = Google.Protobuf.ByteString.Empty

let pipeline () = Yaml.Parser()
