import BazelRunfiles
import Foundation

@main
internal enum RunfilesMain {
  internal static func main() throws {
    let runfiles: Runfiles = try Runfiles.create()
    let url: URL = try runfiles.rlocation(CommandLine.arguments[1])
    print(try String(contentsOf: url, encoding: .utf8), terminator: "")
  }
}
