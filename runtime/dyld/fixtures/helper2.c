/* L02 fixtures: libhelper2.dylib, an @rpath dependency of ObjcPlugin's libhelper that only
 * ObjcPlugin's rpath (@loader_path, its loader's) can find. Original code, Apache-2.0. */
int helper2_zero(void) { return 0; }
