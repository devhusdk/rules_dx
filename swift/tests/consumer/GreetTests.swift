import my_project
import XCTest

internal final class GreetTests: XCTestCase {
  internal func testGreet() {
    XCTAssertEqual(greeting("world"), "hello world")
  }
}
