import XCTest
import my_project

final class GreetTests: XCTestCase {
  func testGreet() {
    XCTAssertEqual(greeting("world"), "hello world")
  }
}
