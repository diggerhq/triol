/* Bundle loaded into `user`: binds to the main executable and to libprov. */
extern int local_val, prov_fn(int);
int *plug_ptr = &local_val;
int plug_entry(void) { return prov_fn(*plug_ptr); }
