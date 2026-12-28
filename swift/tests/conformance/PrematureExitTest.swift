import Foundation
import Testing
import XCTest

func exitEarly(in framework: String) {
  let environment = ProcessInfo.processInfo.environment
  if environment["EXIT_EARLY"] != nil, environment["EXIT_WITH"] ?? framework == framework {
    exit(0)
  }
}

final class PrematureExitTest: XCTestCase {
  func testExits() {
    exitEarly(in: "xctest")
  }

  func testRunsAfter() {
    XCTAssertEqual(1 + 1, 2)
  }
}

@Test func exits() {
  exitEarly(in: "testing")
}

@Test func hidesTheFileFromChildren() {
  #expect(ProcessInfo.processInfo.environment["TEST_PREMATURE_EXIT_FILE"] == nil)
}
