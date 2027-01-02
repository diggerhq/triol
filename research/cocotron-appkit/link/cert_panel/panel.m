// SPDX-License-Identifier: Apache-2.0
#import <SecurityInterface/SFCertificatePanel.h>
#import <Security/SecCertificatePriv.h>
#import <Security/SecTrustPriv.h>

// Untrusted names must not inject extra rows or change display direction.
static NSString *label(CFStringRef value) {
    if (!value) return @"Unavailable";
    NSMutableString *text = [NSMutableString string];
    CFIndex length = CFStringGetLength(value);
    for (CFIndex i = 0; i < length && i < 512; ++i) {
        unsigned c = CFStringGetCharacterAtIndex(value, i);
        if (c >= 32 && c < 127 && c != '\\')
            [text appendFormat:@"%c", c];
        else
            [text appendFormat:@"\\u%04X", c];
    }
    if (length > 512) [text appendString:@" [truncated]"];
    CFRelease(value);
    return length ? text : @"Unavailable";
}

static NSString *serial(SecCertificateRef cert) {
    CFDataRef data = SecCertificateCopySerialNumberData(cert, NULL);
    if (!data) return @"Unavailable";
    NSMutableString *text = [NSMutableString string];
    CFIndex length = CFDataGetLength(data);
    const UInt8 *bytes = CFDataGetBytePtr(data);
    for (CFIndex i = 0; i < length && i < 64; ++i)
        [text appendFormat:@"%02X", (unsigned)bytes[i]];
    if (length > 64) [text appendString:@" [truncated]"];
    CFRelease(data);
    return length ? text : @"Unavailable";
}

static NSString *dateText(CFAbsoluteTime time) {
    return time ? [[NSDate dateWithTimeIntervalSinceReferenceDate:time] description] : @"Unavailable";
}

// Copy input certificates only. Chain construction and trust-result getters
// can run a fresh evaluation on the caller's trust.
static NSArray *summaries(SecTrustRef trust, BOOL group) {
    if (!trust || CFGetTypeID(trust) != SecTrustGetTypeID()) return nil;
    CFArrayRef certs = NULL;
    if (SecTrustCopyInputCertificates(trust, &certs) || !certs) return nil;
    CFIndex count = CFArrayGetCount(certs);
    NSMutableArray *rows = [NSMutableArray array];
    for (CFIndex i = 0; i < count && (group || !i); ++i) {
        SecCertificateRef cert = (SecCertificateRef)CFArrayGetValueAtIndex(certs, i);
        if (!cert || CFGetTypeID(cert) != SecCertificateGetTypeID()) {
            rows = nil;
            break;
        }
        NSString *subject = label(SecCertificateCopySubjectSummary(cert));
        NSString *details = [NSString stringWithFormat:
            @"Issuer: %@\nSerial: %@\nValid from: %@\nValid until: %@",
            label(SecCertificateCopyIssuerSummary(cert)), serial(cert),
            dateText(SecCertificateNotValidBefore(cert)), dateText(SecCertificateNotValidAfter(cert))];
        [rows addObject:@[subject, details]];
    }
    CFRelease(certs);
    return [rows count] ? rows : nil;
}

@implementation SFCertificateView
- (instancetype)initWithFrame:(NSRect)frame rows:(NSArray *)rows {
    if (!(self = [super initWithFrame:frame])) return nil;
    _chain = [rows copy];
    [self setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable];
    _scrollView = [[NSScrollView alloc] initWithFrame:NSMakeRect(8, 42, frame.size.width-16, frame.size.height-50)];
    [_scrollView setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable];
    [_scrollView setHasVerticalScroller:YES];
    NSTextView *text = [[NSTextView alloc] initWithFrame:(NSRect){NSZeroPoint, [_scrollView contentSize]}];
    [text setEditable:NO];
    [text setRichText:NO];
    [text setHorizontallyResizable:NO];
    [text setVerticallyResizable:YES];
    [text setAutoresizingMask:NSViewWidthSizable];
    [_scrollView setDocumentView:text];
    [text release];
    [self addSubview:_scrollView];
    NSButton *close = [[NSButton alloc] initWithFrame:NSMakeRect(frame.size.width-94, 6, 86, 30)];
    [close setAutoresizingMask:NSViewMinXMargin | NSViewMaxYMargin];
    [close setTitle:@"Close"];
    [close setKeyEquivalent:@"\033"];
    [close setTarget:self];
    [close setAction:@selector(dismiss:)];
    [self addSubview:close];
    [close release];
    return self;
}
- (void)dealloc {
    [_chain release];
    [_scrollView release];
    [super dealloc];
}
- (void)drawRect:(NSRect)rect {
    [[NSColor windowBackgroundColor] setFill];
    NSRectFill(rect);
}
- (void)dismiss:(id)sender {
    [[self retain] autorelease];
    [self removeFromSuperview];
}
- (void)refresh {
    NSMutableString *body = [NSMutableString stringWithString:@"Supplied certificates\n"];
    if (_displaysTrust)
        [body appendString:@"Trust status unavailable. This viewer makes no trust decision.\n"];
    NSUInteger i = 0;
    for (NSArray *row in _chain) {
        [body appendFormat:@"\n%lu. Subject: %@\n", (unsigned long)++i, [row objectAtIndex:0]];
        if (!_hidesDetails && _detailsDisclosed)
            [body appendFormat:@"%@\n", [row objectAtIndex:1]];
    }
    NSTextView *text = [_scrollView documentView];
    [text setString:body];
    [text sizeToFit];
    [text scrollRangeToVisible:NSMakeRange(0,0)];
}
- (void)setDisplayTrust:(BOOL)flag { _displaysTrust = flag; [self refresh]; }
- (BOOL)isTrustDisplayed { return _displaysTrust; }
- (void)setEditableTrust:(BOOL)flag { if (flag) [self doesNotRecognizeSelector:_cmd]; }
- (BOOL)isEditable { return NO; }
- (void)setDisplayDetails:(BOOL)flag { _hidesDetails = !flag; [self refresh]; }
- (BOOL)detailsDisplayed { return !_hidesDetails; }
- (void)setDetailsDisclosed:(BOOL)flag { _detailsDisclosed = flag; [self refresh]; }
- (BOOL)detailsDisclosed { return _detailsDisclosed; }
@end

@implementation SFCertificatePanel
- (instancetype)init {
    self = [super initWithContentRect:NSMakeRect(0,0,320,240) styleMask:NSWindowStyleMaskTitled
                              backing:NSBackingStoreBuffered defer:YES];
    if (self) [self setReleasedWhenClosed:NO];
    return self;
}
- (void)dealloc {
    [_certificateView release];
    [super dealloc];
}
- (SFCertificateView *)certificateView { return _certificateView; }

// Legacy releases the panel immediately. The parent retains the independent
// viewer until dismissal. This CPU backend cannot order native sheets.
- (void)beginSheetForWindow:(NSWindow *)window modalDelegate:(id)delegate
             didEndSelector:(SEL)selector contextInfo:(void *)context
                      trust:(SecTrustRef)trust showGroup:(BOOL)group {
    if (delegate || selector || context) {
        [self doesNotRecognizeSelector:_cmd];
        return;
    }
    if (![NSThread isMainThread] || !window || [window attachedSheet] || [_certificateView superview]) return;
    [_certificateView release];
    _certificateView = nil;
    NSView *parent = [window contentView];
    NSRect frame = [parent bounds];
    if (!parent || frame.size.width < 160 || frame.size.height < 120) return;
    for (NSView *child in [parent subviews])
        if ([child isKindOfClass:[SFCertificateView class]]) return;
    NSArray *rows = summaries(trust, group);
    if (!rows) return;
    _certificateView = [[SFCertificateView alloc] initWithFrame:frame rows:rows];
    if (!_certificateView) return;
    [_certificateView refresh];
    [parent addSubview:_certificateView];
}
@end
