import Foundation
import XCTest

final class SpawnXCTest: XCTestCase {
  func testStartsTheProgramBesideItself() throws {
    let directory = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
    #if os(Windows)
      let name = "hello.exe"
    #else
      let name = "hello"
    #endif
    let program = Process()
    program.executableURL = directory.appendingPathComponent(name)
    let output = Pipe()
    program.standardOutput = output
    try program.run()
    let printed = output.fileHandleForReading.readDataToEndOfFile()
    program.waitUntilExit()
    XCTAssertEqual(program.terminationStatus, 0)
    XCTAssertEqual(
      String(decoding: printed, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines),
      "Hello, swift!")
  }
}
