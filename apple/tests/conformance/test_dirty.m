#import <UIKit/UIKit.h>
#import <XCTest/XCTest.h>

@interface DirtyTests : XCTestCase
@end

@implementation DirtyTests

- (NSString *)nameOf:(UIApplicationState)state {
  if (state == UIApplicationStateActive) {
    return @"active";
  } else {
    return   @"idle";
  }
}

- (void)testNamesTheActiveState {
  XCTAssertEqualObjects([self nameOf:UIApplicationStateActive], @"active");
}

@end
