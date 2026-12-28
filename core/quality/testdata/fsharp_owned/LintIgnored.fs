module LintIgnored

// the plugin needs it
// fsharplint:disable-next-line RedundantNewKeyword
let hushed () = new System.Text.StringBuilder()

type ReportedInterface =
    abstract member Show: string -> string
