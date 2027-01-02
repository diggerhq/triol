// SPDX-License-Identifier: Apache-2.0
#import <UserNotifications/UNMutableNotificationContent.h>
#import <UserNotifications/UNNotificationAction.h>
#import <UserNotifications/UNNotificationCategory.h>
#import <UserNotifications/UNNotificationRequest.h>
#import <UserNotifications/UNNotificationResponse.h>
#import <UserNotifications/UNNotificationSettings.h>
#import <UserNotifications/UNUserNotificationCenter.h>
#include <errno.h>

int main(void) {
  @autoreleasepool {
    UNUserNotificationCenter *center =
        [UNUserNotificationCenter currentNotificationCenter];
    if (!center ||
        center != [UNUserNotificationCenter currentNotificationCenter])
      return 1;
    if (![UNNotificationDefaultActionIdentifier
            isEqual:@"com.apple.UNNotificationDefaultActionIdentifier"] ||
        ![UNNotificationDismissActionIdentifier
            isEqual:@"com.apple.UNNotificationDismissActionIdentifier"])
      return 2;
    center.delegate = (id)center;
    if (center.delegate != (id)center)
      return 3;
    center.delegate = nil;
    UNNotificationAction *action =
        [UNNotificationAction actionWithIdentifier:@"open"
                                             title:@"Open"
                                           options:1];
    UNNotificationCategory *category =
        [UNNotificationCategory categoryWithIdentifier:@"message"
                                               actions:@[ action ]
                                     intentIdentifiers:@[]
                                               options:2];
    if (![category.identifier isEqual:@"message"] || category.options != 2 ||
        ![action.identifier isEqual:@"open"] ||
        ![action.title isEqual:@"Open"] || action.options != 1 ||
        [category.actions firstObject] != action)
      return 4;
    NSMutableSet *set = [NSMutableSet setWithObject:category];
    [center setNotificationCategories:set];
    [set removeAllObjects];
    __block int calls = 0, failed = 0;
    [center
        getNotificationCategoriesWithCompletionHandler:^(NSSet *categories) {
          calls++;
          if (![categories containsObject:category])
            failed++;
          [center setNotificationCategories:[NSSet set]];
        }];
    [center
        getNotificationCategoriesWithCompletionHandler:^(NSSet *categories) {
          calls++;
          if (!categories || categories.count)
            failed++;
        }];
    UNMutableNotificationContent *content =
        [[[UNMutableNotificationContent alloc] init] autorelease];
    content.title = @"Title";
    content.subtitle = @"Sub";
    content.body = @"Body";
    content.categoryIdentifier = category.identifier;
    content.userInfo = @{@"session" : @"abc"};
    content.sound = [UNNotificationSound defaultSound];
    UNNotificationRequest *request =
        [UNNotificationRequest requestWithIdentifier:@"id"
                                             content:content
                                             trigger:nil];
    content.title = @"Changed";
    if (![request.identifier isEqual:@"id"] ||
        ![request.content.title isEqual:@"Title"] ||
        ![request.content.subtitle isEqual:@"Sub"] ||
        ![request.content.body isEqual:@"Body"] ||
        ![request.content.categoryIdentifier isEqual:@"message"] ||
        !request.content.sound ||
        ![request.content.userInfo[@"session"] isEqual:@"abc"] ||
        request.trigger)
      return 5;
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
                          completionHandler:^(BOOL granted, NSError *error) {
                            calls++;
                            if (granted || error.code != ENOTSUP ||
                                ![error.domain isEqual:NSPOSIXErrorDomain])
                              failed++;
                          }];
    [center getNotificationSettingsWithCompletionHandler:^(
                UNNotificationSettings *settings) {
      calls++;
      if (!settings ||
          settings.authorizationStatus != UNAuthorizationStatusNotDetermined ||
          settings.alertSetting != UNNotificationSettingNotSupported)
        failed++;
    }];
    [center addNotificationRequest:request
             withCompletionHandler:^(NSError *error) {
               calls++;
               if (error.code != ENOTSUP ||
                   ![error.domain isEqual:NSPOSIXErrorDomain])
                 failed++;
             }];
    [center removeDeliveredNotificationsWithIdentifiers:@[ @"id" ]];
    [center getDeliveredNotificationsWithCompletionHandler:^(
                NSArray *notifications) {
      calls++;
      if (!notifications || notifications.count)
        failed++;
    }];
    if (failed || calls != 6)
      return 6;
  }
  return 37;
}
