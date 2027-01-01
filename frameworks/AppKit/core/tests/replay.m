#import "Core.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

extern char pixels[8][12];
extern NSRect lastDamage;
extern unsigned presents;
extern NSUInteger cursor;
extern void fill(void *, NSRect, char);

@interface Tile : NSView {
@public
    char color;
    NSRect last;
}
@end
@implementation Tile
- (void)drawRect:(NSRect)dirty {
    last = dirty;
    fill([[NSGraphicsContext currentContext] CGContext],dirty,color);
}
- (void)mouseDown:(NSEvent *)e {
    assert([e window] == [self window]);
    NSPoint p = [e locationInWindow];
    printf("%c mouse %.0f %.0f\n",color,p.x,p.y);
    [super mouseDown:e];
}
- (void)keyDown:(NSEvent *)e {
    printf("%c key\n",color);
    [super keyDown:e];
}
@end

@interface Demo : NSApplication
@end
@implementation Demo
- (void)mouseDown:(NSEvent *)e { (void)e; puts("app mouse"); }
- (void)keyDown:(NSEvent *)e { (void)e; puts("app key"); }
@end

static Tile *tile(NSView *root, NSRect r, char color) {
    Tile *v = [[Tile alloc] initWithFrame:r];
    v->color = color;
    [root addSubview:v];
    [v release];
    return v;
}
static NSWindow *window(NSRect r) {
    return [[NSWindow alloc] initWithContentRect:r styleMask:U01Titled backing:2 defer:NO];
}
int main(void) {
    NSApplication *app = [Demo sharedApplication];
    NSWindow *rear = window((NSRect){{0,0},{8,6}});
    NSWindow *front = window((NSRect){{3,1},{8,6}});
    Tile *a = tile([rear contentView],(NSRect){{0,0},{8,6}},'A');
    Tile *b = tile([front contentView],(NSRect){{0,0},{8,6}},'B');
    Tile *c = tile(b,(NSRect){{1,1},{3,3}},'C');
    [c setWantsLayer:YES];
    assert(![front makeFirstResponder:a]);
    assert([front makeFirstResponder:c]);
    assert([rear makeFirstResponder:a]);
    [rear makeKeyAndOrderFront:nil];
    [front makeKeyAndOrderFront:nil];
    [app updateWindows];
    assert(![NSGraphicsContext currentContext] && [c wantsLayer]);
    assert(presents == 1);
    for (int y = 7; y >= 0; --y) {
        for (int x = 0; x < 12; x++) putchar(pixels[y][x] ?: '.');
        putchar('\n');
    }
    [c setNeedsDisplayInRect:(NSRect){{-1,1},{2,4}}];
    [c setNeedsDisplayInRect:(NSRect){{1,2},{1,1}}];
    [app updateWindows];
    [app updateWindows];
    assert(presents == 2 && lastDamage.origin.x == 4 && lastDamage.origin.y == 3);
    assert(c->last.origin.x == 0 && c->last.origin.y == 1 &&
           c->last.size.width == 2 && c->last.size.height == 2);
    [app run];
    [c setWantsLayer:NO];
    [front setLevel:2];
    [rear makeKeyAndOrderFront:nil];
    [app updateWindows];
    assert([rear isKeyWindow] && pixels[1][3] == 'B');
    NSWindow *sheet = window((NSRect){{0,6},{2,2}});
    tile([sheet contentView],(NSRect){{0,0},{2,2}},'S');
    [rear attachSheet:sheet];
    [app updateWindows];
    assert(pixels[6][0] == 'S');
    assert([rear isMainWindow] && [sheet isKeyWindow]);
    [rear endSheet:sheet];
    [app updateWindows];
    assert(!pixels[6][0]);
    assert([rear isKeyWindow] && ![rear attachedSheet]);
    [[NSCursor crosshairCursor] set];
    assert(cursor == 1);
    [[NSCursor arrowCursor] set];
    assert(cursor == 0);
    [sheet release];
    [rear release];
    [front release];
}
