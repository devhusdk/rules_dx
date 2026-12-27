#import <Foundation/Foundation.h>

@interface DXGreeter : NSObject
- (NSString *)greet:(NSString *)name;
@end

NSString *DXNonArcGreeting(void);
