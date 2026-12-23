import Foundation
import XCTest

final class SimulatorXCTest: XCTestCase {
  func testReadsAVariableAndARunfile() throws {
    let environment = ProcessInfo.processInfo.environment
    XCTAssertEqual(environment["DX_GREETING"], "hello env")
    let runfiles = try XCTUnwrap(environment["RUNFILES_DIR"])
    let key = try XCTUnwrap(environment["DX_GREETING_KEY"])
    let text = try String(contentsOfFile: "\(runfiles)/\(key)", encoding: .utf8)
    XCTAssertEqual(text, "hello simulator\n")
  }
}
