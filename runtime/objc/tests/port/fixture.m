/* R01 fixture image (original, Apache-2.0): a class, a category, a protocol,
   a selector reference and a +load class, so every ObjC section kind the
   port looks up is present. Linked as an arm64 macOS dylib; never run. */
__attribute__((objc_root_class))
@interface Root { void *isa; } + (void)load; - (int)answer; @end
@protocol Probe - (int)answer; @end
@interface Leaf : Root <Probe> @end
@interface Leaf (Extra) - (int)more; @end
@implementation Root + (void)load {} - (int)answer { return 42; } @end
@implementation Leaf - (int)answer { return [super answer] - 35; } @end
@implementation Leaf (Extra) - (int)more { return [self answer] + 1; } @end
int fixture_call(id o) { return [(Leaf *)o more]; }
