/* Test configuration only (R03): declarations of the Foundation methods the
 * test's dispatch sites send, so clang picks the right return registers
 * (Darling's real build gets them from its Foundation headers). */
typedef unsigned long NSUInteger;
typedef uint16_t unichar;
typedef struct _NSRange { NSUInteger location, length; } NSRange;
static inline NSRange NSMakeRange(NSUInteger l, NSUInteger n) { NSRange r = { l, n }; return r; }
__attribute__((objc_root_class)) @interface NSObject @end
@interface NSString : NSObject
- (NSUInteger)length;
- (unichar)characterAtIndex:(NSUInteger)i;
- (void)getCharacters:(unichar *)b range:(NSRange)r;
@end
@interface NSArray : NSObject
- (NSUInteger)count;
@end
