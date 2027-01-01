/* Tirol non-Darling build profile for Cocotron AppKit (N01-2-1).
 * Original declarations, no upstream text. Apache-2.0.
 *
 * Darling's Cocotron AppKit (darling-cocotron 28b9a60) keeps a few
 * declarations behind `#ifdef DARLING`. Tirol is not Darling and does not
 * define DARLING (it switches other Darling-only paths), so this header
 * supplies just the declarations the N01-2 build needs, by `-include`.
 * declarations.json lists each one with the fact it is written from; the
 * checker removes one line at a time by its `decl:` marker for the negative
 * control, so keep one declaration per line.
 *
 * Under a DARLING build the upstream headers declare all of this already,
 * so the header does nothing there.
 */
#ifndef TIROL_COCOTRON_PROFILE_H
#define TIROL_COCOTRON_PROFILE_H
#ifndef DARLING

/* Nib loading trace macro: a no-op, like upstream's non-debug variant. The
 * upstream header defines it only when IBOutlet is not yet a macro, and clang
 * predefines IBOutlet for Apple targets. */
#define NIBDEBUG(...) /* decl: NIBDEBUG */

#ifdef __OBJC__
#ifdef __cplusplus
extern "C" {
#endif
/* Window ordering notification names. NSWindow.m defines them; the public
 * NSWindow.h declares them only for DARLING builds. */
extern NSString *const NSWindowWillOrderOnScreenNotification; /* decl: NSWindowWillOrderOnScreenNotification */
extern NSString *const NSWindowWillOrderOffScreenNotification; /* decl: NSWindowWillOrderOffScreenNotification */
#ifdef __cplusplus
}
#endif
#endif /* __OBJC__ */

#endif /* !DARLING */
#endif
