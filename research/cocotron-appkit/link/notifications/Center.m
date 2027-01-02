// SPDX-License-Identifier: Apache-2.0
#import <UserNotifications/UNNotification.h>
#import <UserNotifications/UNNotificationRequest.h>
#import <UserNotifications/UNNotificationSettings.h>
#import <UserNotifications/UNUserNotificationCenter.h>
#include <errno.h>

// This runtime has no authorization UI or notification delivery service.
// Fail at the API boundary without changing the user's authorization state.
static NSError *unavailable(void) {
  return [NSError errorWithDomain:NSPOSIXErrorDomain code:ENOTSUP userInfo:nil];
}

@implementation UNUserNotificationCenter {
  NSSet *_categories;
  NSMutableDictionary *_delivered;
}
@synthesize delegate = _delegate;

+ (instancetype)currentNotificationCenter {
  static UNUserNotificationCenter *center;
  @synchronized([UNUserNotificationCenter class]) {
    if (!center)
      center = [[UNUserNotificationCenter alloc] init];
    return center;
  }
}

- (instancetype)init {
  if ((self = [super init])) {
    _categories = [[NSSet alloc] init];
    _delivered = [[NSMutableDictionary alloc] init];
  }
  return self;
}

- (void)dealloc {
  [_categories release];
  [_delivered release];
  [super dealloc];
}

- (void)setNotificationCategories:(NSSet *)categories {
  NSSet *copy = [categories copy];
  @synchronized(self) {
    [_categories release];
    _categories = copy;
  }
}

- (void)getNotificationCategoriesWithCompletionHandler:
    (void (^)(NSSet<UNNotificationCategory *> *))handler {
  NSSet *snapshot;
  @synchronized(self) {
    snapshot = [_categories retain];
  }
  if (handler)
    handler(snapshot);
  [snapshot release];
}

- (void)getNotificationSettingsWithCompletionHandler:
    (void (^)(UNNotificationSettings *))handler {
  if (handler)
    handler([[[UNNotificationSettings alloc] init] autorelease]);
}

- (void)requestAuthorizationWithOptions:(UNAuthorizationOptions)options
                      completionHandler:(void (^)(BOOL, NSError *))handler {
  if (handler)
    handler(NO, unavailable());
}

- (void)addNotificationRequest:(UNNotificationRequest *)request
         withCompletionHandler:(void (^)(NSError *))handler {
  if (handler)
    handler(unavailable());
}

- (void)removeDeliveredNotificationsWithIdentifiers:(NSArray *)identifiers {
  @synchronized(self) {
    [_delivered removeObjectsForKeys:identifiers];
  }
}

- (void)getDeliveredNotificationsWithCompletionHandler:
    (void (^)(NSArray<UNNotification *> *))handler {
  NSArray *snapshot;
  @synchronized(self) {
    snapshot = [_delivered allValues];
  }
  if (handler)
    handler(snapshot);
}
@end
