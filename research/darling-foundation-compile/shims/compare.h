#import <Foundation/NSNumber.h>
@interface NSNumber (ReverseComparison)
- (NSComparisonResult)_reverseCompare:(NSNumber *)value;
@end
