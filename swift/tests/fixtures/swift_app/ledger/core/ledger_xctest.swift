import LedgerCore
import XCTest

internal final class LedgerXCTest: XCTestCase {
  internal func testTotal() {
    let entries: [Entry] = [Entry(name: "tea", cents: 250), Entry(name: "milk", cents: 120)]
    XCTAssertEqual(total(entries), 370)
  }

  internal func testDigest() {
    XCTAssertEqual(digest("a"), 0xE40C_292C)
  }
}
