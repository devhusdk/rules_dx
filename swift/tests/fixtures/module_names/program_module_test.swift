import XCTest

final class ProgramModuleTest: XCTestCase {
  func testModuleName() {
    XCTAssertEqual(
      #fileID.split(separator: "/").first, "swift_tests_fixtures_module_names_program_module_test")
  }
}
