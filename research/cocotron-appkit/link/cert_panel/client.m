// SPDX-License-Identifier: Apache-2.0
#import <SecurityInterface/SFCertificatePanel.h>
#include <unistd.h>
#include "certs.h"

#define CHECK(x) do { if (!(x)) return __LINE__ + 40; } while (0)

static SecCertificateRef load(const UInt8 *data, CFIndex size) {
    CFDataRef der = CFDataCreate(NULL, data, size);
    if (!der) return NULL;
    SecCertificateRef result = SecCertificateCreateWithData(NULL, der);
    CFRelease(der);
    return result;
}

static void display(SFCertificatePanel *panel, NSWindow *parent, SecTrustRef trust) {
    [panel beginSheetForWindow:parent modalDelegate:nil didEndSelector:NULL
                   contextInfo:NULL trust:trust showGroup:YES];
}

int main(void) {
    @autoreleasepool {
        CHECK([NSApplication sharedApplication]);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,360,220)
            styleMask:NSTitledWindowMask backing:NSBackingStoreBuffered defer:YES];
        CHECK(window);
        SecCertificateRef a = load(firstDER, sizeof(firstDER));
        SecCertificateRef b = load(secondDER, sizeof(secondDER));
        CHECK(a && b);
        SecPolicyRef policy = SecPolicyCreateBasicX509();
        SecTrustRef trust = NULL;
        const void *items[] = {a,b};
        CFArrayRef input = CFArrayCreate(NULL, items, 2, &kCFTypeArrayCallBacks);
        CHECK(policy && input && !SecTrustCreateWithCertificates(input, policy, &trust) && trust);
        CFRelease(input);
        CFRelease(policy);
        CFRelease(a);
        CFRelease(b);
        NSView *parent = [window contentView];
        NSUInteger initial = [[parent subviews] count];
        SFCertificatePanel *panel = [[SFCertificatePanel alloc] init];
        CHECK(panel);
        display(panel,window,NULL);
        display(panel,window,(SecTrustRef)CFSTR("wrong type"));
        display(panel,nil,trust);
        CHECK(![panel certificateView] && [[parent subviews] count] == initial);
        display(panel,window,trust);
        SFCertificateView *view = [panel certificateView];
        CHECK(view && [view superview] == parent);
        [view setDisplayTrust:YES];
        [view setEditableTrust:NO];
        [view setDisplayDetails:YES];
        [view setDetailsDisclosed:YES];
        CHECK(![view isEditable] && [view detailsDisclosed] && [view isTrustDisplayed]);
        SFCertificatePanel *other = [[SFCertificatePanel alloc] init];
        display(other,window,trust);
        CHECK(other && ![other certificateView]);
        [other release];
        [panel release];
        CFRelease(trust);
        CHECK([[parent subviews] count] == initial + 1);
        NSTextView *text = nil;
        NSButton *close = nil;
        for (NSView *child in [view subviews]) {
            if ([child isKindOfClass:[NSScrollView class]]) text = [(NSScrollView *)child documentView];
            if ([child isKindOfClass:[NSButton class]]) close = (NSButton *)child;
        }
        CHECK(text && ![text isEditable] && close);
        NSString *body = [text string];
        CHECK(body && [body rangeOfString:@"Trust status unavailable"].location != NSNotFound);
        CHECK([body rangeOfString:@"Amazon Root CA 1"].location != NSNotFound);
        CHECK([body rangeOfString:@"Amazon Root CA 2"].location != NSNotFound);
        CHECK([body rangeOfString:@"066C9FCF99BF8C0A39E2F0788A43E696365BCA"].location != NSNotFound);
        CHECK([body rangeOfString:@"066C9FD29635869F0A0FE58678F85B26BB8A37"].location != NSNotFound);
        [view setDetailsDisclosed:NO];
        CHECK([[text string] rangeOfString:@"Serial:"].location == NSNotFound);
        [view setDetailsDisclosed:YES];
        [window makeKeyAndOrderFront:nil];
        [window display];
        [window flushWindow];
        [close performClick:nil];
        CHECK([[parent subviews] count] == initial);
        [window orderOut:nil];
        [window release];
    }
    write(2,"certificate viewer passed\n",26);
    return 37;
}
