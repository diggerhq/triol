/* Tirol AppKit process-init shim (N01-2). Original declarations, no upstream text.
 *
 * Darling's Cocotron AppKit calls into process-init hooks that upstream
 * Cocotron's own Foundation provided and that darling-foundation does not
 * declare. Outside a DARLING build (Tirol is not Darling) NSApplicationMain
 * calls the first one. Each line below is one hook, one declaration; the
 * checker removes a line by its name for the negative control.
 *
 * These are declarations only: nothing here defines a hook. The undefined
 * references they leave in the objects are listed in results/summary.json
 * for U01, which owns the definitions.
 */
#ifndef TIROL_APPKIT_SHIM_H
#define TIROL_APPKIT_SHIM_H
#ifdef __cplusplus
extern "C" {
#endif

/* Record the process arguments before NSApplicationMain builds the app
 * (argc/argv as main received them). */
void __NSInitializeProcess(int argc, const char *argv[]); /* hook: __NSInitializeProcess */

#ifdef __cplusplus
}
#endif
#endif
