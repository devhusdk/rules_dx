#import <UIKit/UIKit.h>
#import <XCTest/XCTest.h>

@interface GreetTests : XCTestCase
@end

@implementation GreetTests

- (void)testAppHasADelegate {
  XCTAssertNotNil(UIApplication.sharedApplication.delegate);
}

@end
