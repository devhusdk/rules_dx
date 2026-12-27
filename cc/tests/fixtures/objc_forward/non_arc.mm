#import "greeter.h"

#include <string>

NSString *DXNonArcGreeting(void) {
  DXGreeter *const greeter = [[DXGreeter alloc] init];
  const std::string out = [[greeter greet:@"non_arc"] UTF8String];
  [greeter release];
  return [NSString stringWithUTF8String:out.c_str()];
}
