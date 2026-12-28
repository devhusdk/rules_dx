module Messages

open System.Reflection
open System.Resources

let hello () =
    ResourceManager("messages.Texts", Assembly.GetExecutingAssembly()).GetString("Hello")
