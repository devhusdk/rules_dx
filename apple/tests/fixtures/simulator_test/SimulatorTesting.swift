import Foundation
import Testing

@Test func readsAVariableAndARunfile() throws {
  let environment = ProcessInfo.processInfo.environment
  #expect(environment["DX_GREETING"] == "hello env")
  let runfiles = try #require(environment["RUNFILES_DIR"])
  let key = try #require(environment["DX_GREETING_KEY"])
  let text = try String(contentsOfFile: "\(runfiles)/\(key)", encoding: .utf8)
  #expect(text == "hello simulator\n")
}
