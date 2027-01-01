/*
 * Stub of the U10 appearance seam (frameworks/AppKit/appearance/), test
 * configuration only. U10 is not on main; its real NSAppearance resolves the
 * effective appearance of a view/window and hands its name to the asset
 * lookup. This stub only holds a current name, as
 * NSAppearance.currentDrawingAppearance would.
 */
#ifndef U12_APPEARANCE_STUB_H
#define U12_APPEARANCE_STUB_H

#define STUB_APPEARANCE_AQUA "NSAppearanceNameAqua"
#define STUB_APPEARANCE_DARK "NSAppearanceNameDarkAqua"

static const char *stub_current_appearance = STUB_APPEARANCE_AQUA;

static inline void stub_appearance_set(const char *name) { stub_current_appearance = name; }
static inline const char *stub_appearance_current(void) { return stub_current_appearance; }

#endif
