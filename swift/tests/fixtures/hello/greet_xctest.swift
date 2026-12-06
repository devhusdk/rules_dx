import Greet
import XCTest

internal final class GreetXCTest: XCTestCase {
  internal func testGreet() {
    XCTAssertEqual(greeting("swift"), "Hello, swift!")
  }
}
