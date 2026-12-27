#import <UIKit/UIKit.h>
#import <XCTest/XCTest.h>

@interface LedgerHostTests : XCTestCase
@end

@implementation LedgerHostTests

- (void)testRunsInTheLedgerApp {
  XCTAssertNotNil(UIApplication.sharedApplication.delegate);
  XCTAssertEqualObjects(NSBundle.mainBundle.bundleIdentifier,
                        @"com.example.ledger");
}

@end
