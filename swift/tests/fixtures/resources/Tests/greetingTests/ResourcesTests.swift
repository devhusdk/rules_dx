import XCTest

@testable import greeting

final class ResourcesTests: XCTestCase {
  func testResourcesKeepTheirPlaceInTheBundle() {
    let cases: [(String, String?, String)] = [
      ("processed", nil, "processed\n"),
      ("kept", "Kept/sub", "kept\n"),
    ]
    for (name, directory, text) in cases {
      XCTAssertEqual(resourceText(name, in: directory), text, name)
    }
  }
}
