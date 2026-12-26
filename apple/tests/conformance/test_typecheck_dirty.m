#import <UIKit/UIKit.h>
#import <XCTest/XCTest.h>

@interface TypecheckDirtyTests : XCTestCase
@end

@implementation TypecheckDirtyTests

- (void)testReadsAPropertyThatUIKitLacks {
  NSInteger count = UIApplication.sharedApplication.missingCount;
  XCTAssertEqual(count, 0);
}

@end
