#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/** Tone of a greeting. */
typedef NS_ENUM(NSInteger, DXTone) {
  DXToneFormal = 1, /**< Formal. */
  DXToneCasual,     /**< Casual. */
};

/** Block called with a greeting. */
typedef void (^DXHandler)(NSString *greeting);

/** Key. */
FOUNDATION_EXPORT NSString *const DXGreeterKey;

/** Makes greetings. */
@protocol DXGreeting <NSObject>
/** Greets.
 * @param name Who.
 * @return The greeting. */
- (NSString *)greet:(NSString *)name;
@optional
/** Maybe. */
- (void)maybe;
@end

/** Greeter. */
@interface DXGreeter : NSObject <DXGreeting>
/** The tone. */
@property(nonatomic, readonly, copy, nullable) NSString *tone;
/** Makes one.
 * @param name Who.
 * @param tone How. */
+ (instancetype)greeterWithName:(NSString *)name
                           tone:(DXTone)tone NS_SWIFT_NAME(make(name:tone:));
- (instancetype)init NS_UNAVAILABLE;
@end

/** More. */
@interface DXGreeter (Extras)
/** Shouts. */
- (void)shout;
@end

/** Adds. */
int DXAdd(int a, int b);

NS_ASSUME_NONNULL_END
