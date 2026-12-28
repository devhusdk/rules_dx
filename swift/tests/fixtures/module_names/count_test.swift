import XCTest

@testable import Counter

final class CountTest: XCTestCase {
  func testText() { XCTAssertEqual(Count.text, "9 lives") }
}
