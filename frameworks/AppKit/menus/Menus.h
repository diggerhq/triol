// Tirol AppKit menus (U06). Original code from public interface facts.
#import <AppKit/AppKit.h>

@class NSMenu;

@protocol NSMenuItemValidation
- (BOOL)validateMenuItem:(id)menuItem;
@end

@protocol NSUserInterfaceValidations
- (BOOL)validateUserInterfaceItem:(id)item;
@end

@interface NSMenuItem : NSObject {
    NSString *title, *key;
    SEL action;
    id target;           // not retained, as on the Mac
    NSUInteger mask;
    NSInteger tag, state;
    BOOL enabled, hidden, separator;
@package
    NSMenu *submenu;     // retained
    NSMenu *owner;       // not retained
}
+ (NSMenuItem *)separatorItem;
- (id)initWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k;
- (NSString *)title;
- (void)setTitle:(NSString *)t;
- (SEL)action;
- (void)setAction:(SEL)a;
- (id)target;
- (void)setTarget:(id)t;
- (NSString *)keyEquivalent;
- (void)setKeyEquivalent:(NSString *)k;
- (NSUInteger)keyEquivalentModifierMask;
- (void)setKeyEquivalentModifierMask:(NSUInteger)m;
- (BOOL)isEnabled;
- (void)setEnabled:(BOOL)e;
- (BOOL)isHidden;
- (void)setHidden:(BOOL)h;
- (BOOL)isSeparatorItem;
- (NSInteger)tag;
- (void)setTag:(NSInteger)t;
- (NSInteger)state;
- (void)setState:(NSInteger)s;
- (BOOL)hasSubmenu;
- (NSMenu *)submenu;
- (void)setSubmenu:(NSMenu *)m;
- (NSMenu *)menu;
- (void)setView:(id)view;             // T0 UNSUPPORTED menu_item_view
@end

enum { U06MaxItems = 48 };

@interface NSMenu : NSObject {
    NSString *title;
    NSMenuItem *items[U06MaxItems];
    unsigned count;
    BOOL autoenables;
@package
    NSMenu *supermenu;   // not retained
}
+ (void)popUpContextMenu:(NSMenu *)m withEvent:(NSEvent *)e forView:(NSView *)v;
+ (void)setMenuBarVisible:(BOOL)visible;  // T0 UNSUPPORTED menu_bar_visible
- (id)initWithTitle:(NSString *)t;
- (NSString *)title;
- (NSMenu *)supermenu;
- (void)addItem:(NSMenuItem *)item;
- (void)insertItem:(NSMenuItem *)item atIndex:(NSInteger)index;
- (NSMenuItem *)addItemWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k;
- (void)removeItemAtIndex:(NSInteger)index;
- (void)removeItem:(NSMenuItem *)item;
- (NSInteger)numberOfItems;
- (NSMenuItem *)itemAtIndex:(NSInteger)index;
- (NSInteger)indexOfItem:(NSMenuItem *)item;
- (NSMenuItem *)itemWithTitle:(NSString *)t;
- (NSMenuItem *)itemWithTag:(NSInteger)t;
- (void)setSubmenu:(NSMenu *)m forItem:(NSMenuItem *)item;
- (BOOL)autoenablesItems;
- (void)setAutoenablesItems:(BOOL)flag;
- (void)update;
- (BOOL)performKeyEquivalent:(NSEvent *)e;
- (void)performActionForItemAtIndex:(NSInteger)index;
- (BOOL)popUpMenuPositioningItem:(NSMenuItem *)i atLocation:(NSPoint)p
                          inView:(NSView *)v;  // T0 UNSUPPORTED menu_popup_positioning
@end

// ---- Tirol menu-bar boundary (proposed MB0 v0, see README) ----
// Hooks U01's NSApplication calls. Implemented in Menus.m.
void U06MainMenuChanged(NSMenu *menu);
void U06ServicesMenuChanged(NSMenu *menu);
void U06MenusNeedUpdate(void);
// Shell asks the app to run the item at a dotted path ("1.0"). Returns 1 when
// the action was sent, 0 when the item is disabled or no target takes it.
int U06MenuBarPerform(const char *path);
// Serialize a menu as MB0 lines. Returns length, or -1 on overflow.
long U06Export(NSMenu *menu, const char *kind, char *out, unsigned long cap);

// Ports supplied by the runtime (the menu-bar server client).
void U06BarPublish(const char *lines, unsigned long len);
// Shows a contextual menu; writes the chosen path into `path` or returns NO.
BOOL U06BarPopUp(const char *lines, unsigned long len, NSPoint where,
                 char *path, unsigned long cap);
_Noreturn void U06Unsupported(const char *what);
