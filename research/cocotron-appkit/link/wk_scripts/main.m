// SPDX-License-Identifier: Apache-2.0
#import <Foundation/Foundation.h>
#import <WebKit/WKContentRuleListStore.h>
#import <WebKit/WKUserContentController.h>
#import <WebKit/WKUserScript.h>
#import <WebKit/WKWebViewConfiguration.h>
#include <unistd.h>
#define MARK(x) write(2, x "\n", sizeof(x))
#ifdef REQUIRE_VIEWS
#import <WebKit/WKWebView.h>
#import <WebKit/WebView.h>
#endif
@interface WebPreferences : NSObject
- (BOOL)javaScriptCanOpenWindowsAutomatically;
- (void)setJavaScriptCanOpenWindowsAutomatically:(BOOL)value;
- (BOOL)isJavaScriptEnabled;
- (void)setJavaScriptEnabled:(BOOL)value;
@end

int main(void) {
  @autoreleasepool {
#ifdef REQUIRE_VIEWS
    if (![WKWebView class] || ![WebView class])
      return 40;
#endif
    WebPreferences *legacy = [WebPreferences new];
    if (![legacy isJavaScriptEnabled])
      return 41;
    [legacy setJavaScriptEnabled:NO];
    if ([legacy isJavaScriptEnabled])
      return 42;
    [legacy setJavaScriptCanOpenWindowsAutomatically:YES];
    if (![legacy javaScriptCanOpenWindowsAutomatically])
      return 49;
    [legacy setJavaScriptCanOpenWindowsAutomatically:NO];
    if ([legacy javaScriptCanOpenWindowsAutomatically])
      return 50;
    MARK("preferences");
    NSMutableString *source = [NSMutableString stringWithString:@"first"];
    WKUserScript *a = [[WKUserScript alloc]
          initWithSource:source
           injectionTime:WKUserScriptInjectionTimeAtDocumentStart
        forMainFrameOnly:YES];
    [source appendString:@" changed"];
    WKUserScript *b = [[WKUserScript alloc]
          initWithSource:source
           injectionTime:WKUserScriptInjectionTimeAtDocumentEnd
        forMainFrameOnly:NO];
    if (![a.source isEqual:@"first"] || ![b.source isEqual:source] ||
        !a.isForMainFrameOnly || b.isForMainFrameOnly ||
        a.injectionTime != WKUserScriptInjectionTimeAtDocumentStart ||
        b.injectionTime != WKUserScriptInjectionTimeAtDocumentEnd)
      return 43;
    MARK("scripts");
    WKUserContentController *c = [WKUserContentController new];
    [c addUserScript:a];
    [c addUserScript:b];
    NSArray *saved = c.userScripts;
    if (saved.count != 2 || saved[0] != a || saved[1] != b)
      return 44;
    MARK("order");
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    if (!config.userContentController ||
        config.userContentController.userScripts.count)
      return 45;
    config.userContentController = c;
    WKWebViewConfiguration *copy = [config copy];
    config.userContentController = [WKUserContentController new];
    if (copy == config || copy.userContentController != c ||
        config.userContentController == c)
      return 46;
    [c removeAllUserScripts];
    if (copy.userContentController.userScripts.count || saved.count != 2)
      return 47;
    MARK("configuration");
    WKContentRuleListStore *store = [WKContentRuleListStore defaultStore];
    WKContentRuleListStore *other =
        [WKContentRuleListStore storeWithURL:[NSURL fileURLWithPath:@"/tmp"]];
    if (!store || !other || store != [WKContentRuleListStore defaultStore] ||
        store == other)
      return 48;
    MARK("stores");
    return 37;
  }
}
