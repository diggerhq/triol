/* Umbrella: re-exports libprov (LC_REEXPORT_DYLIB) and adds one symbol of its own. */
extern int prov_data;
int *umb_ptr = &prov_data;
int umb_fn(void) { return *umb_ptr; }
