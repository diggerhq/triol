/* Provider: data, functions, a weak definition and a thread-local. */
int prov_data = 7;
int prov_arr[8] = {1, 2, 3, 4, 5, 6, 7, 8};
int prov_fn(int x) { return x + 1; }
__attribute__((weak)) int prov_weak(void) { return 3; }
__thread int prov_tls = 5;
