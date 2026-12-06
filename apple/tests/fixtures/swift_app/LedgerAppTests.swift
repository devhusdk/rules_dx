import Foundation
import LedgerCore
import LedgerKit
import UIKit
import XCTest

internal final class LedgerAppTests: XCTestCase {
  internal func testRustTotalsLedgerLines() {
    XCTAssertEqual(ledger_total("tea 450\nbread 325\n"), 775)
    XCTAssertEqual(ledger_total("broken"), -1)
  }

  internal func testSwiftSkipsBlankLinesAndRejectsMalformedOnes() {
    XCTAssertEqual(Ledger(text: "tea 450\n   \nbread 325\n")?.total, 775)
    XCTAssertNil(Ledger(text: "broken"))
  }

  internal func testRustRunsOnTheSimulator() {
    XCTAssertEqual(String(cString: ledger_platform()), "iphonesimulator")
  }

  internal func testHostAppLoadedTheBundledEntries() throws {
    let delegate: UIApplicationDelegate = try XCTUnwrap(UIApplication.shared.delegate)
    XCTAssertTrue(NSStringFromClass(type(of: delegate)).contains("LedgerAppDelegate"))
    let path: String = try XCTUnwrap(Bundle.main.path(forResource: "entries", ofType: "txt"))
    let text: String = try String(contentsOfFile: path, encoding: .utf8)
    XCTAssertEqual(ledger_total(text), 1_375)
    XCTAssertEqual(Ledger(text: text)?.total, 1_375)
  }

  internal func testSwiftAndRustAgreeOnAnAddedEntry() throws {
    let path: String = try XCTUnwrap(Bundle.main.path(forResource: "entries", ofType: "txt"))
    let text: String = try String(contentsOfFile: path, encoding: .utf8)
    var ledger: Ledger = try XCTUnwrap(Ledger(text: text))
    ledger.add(cents: 500)
    XCTAssertEqual(ledger.total, 1_875)
    XCTAssertEqual(ledger_total(text + "cake 500\n"), 1_875)
    XCTAssertEqual(
      ledger.state(platform: "iphonesimulator", total: ledger.total),
      "platform=iphonesimulator\ntotal=1_875\n")
  }
}
