/* Main executable: rebases, binds with positive and negative addends, a weak import
 * through flat lookup, a weak definition, a thread-local import, a bind through an
 * umbrella, 17 libraries and a table long enough to chain across several pages. */
extern int prov_data, prov_arr[8], prov_fn(int), prov_weak(void), umb_fn(void);
extern __thread int prov_tls;
extern int prov_missing(void) __attribute__((weak_import));
#define F(n) extern int f##n(void);
F(1) F(2) F(3) F(4) F(5) F(6) F(7) F(8) F(9) F(10) F(11) F(12) F(13) F(14) F(15) F(16) F(17)
int local_val = 9;
int *p_local = &local_val;
int *p_prov = &prov_data;
int *p_prov_add = &prov_data + 4;
int *p_prov_neg = &prov_arr[0] - 3;
void *p_fn = (void *)prov_fn;
void *p_missing = (void *)prov_missing;
int (*libs[])(void) = {f1, f2, f3, f4, f5, f6, f7, f8, f9, f10, f11, f12, f13, f14, f15, f16, f17};
#define R4(x) x, x + 1, x + 2, x + 3
#define R16(x) R4(x), R4(x + 4), R4(x + 8), R4(x + 12)
#define R64(x) R16(x), R16(x + 16), R16(x + 32), R16(x + 48)
#define R256(x) R64(x), R64(x + 64), R64(x + 128), R64(x + 192)
int *table[5120] = {R256(&local_val), R256(&local_val), R256(&local_val), R256(&local_val),
                    R256(&local_val), R256(&local_val), R256(&local_val), R256(&local_val),
                    [4000] = &prov_data, [5119] = &local_val};
__attribute__((weak)) int my_weak(void) { return 1; }
int main(void) {
    int s = prov_fn(*p_local) + my_weak() + prov_weak() + umb_fn() + prov_tls + libs[16]();
    if (prov_missing) s += prov_missing();
    return s;
}
