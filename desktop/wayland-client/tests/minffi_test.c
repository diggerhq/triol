/* SPDX-License-Identifier: Apache-2.0
 * X02 mini-ffi tests.
 *   minffi-test            call real functions through ffi_call, check every argument
 *   minffi-test layout SIG print Darwin arm64 stack offsets for SIG (i=sint32,
 *                          u=uint32, p=pointer), one per stack argument
 */
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <ffi.h>

static int fails;
static uint64_t seen[24];
static int nseen;

#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

/* The listener shapes libwayland calls: (data, proxy, args...). */
static void f2(void *d, void *p) { seen[0] = (uintptr_t)d; seen[1] = (uintptr_t)p; nseen = 2; }
static void f_ipi(void *d, void *p, int32_t a, void *b, uint32_t c)
{ seen[0] = (uintptr_t)d; seen[1] = (uintptr_t)p; seen[2] = (uint64_t)(int64_t)a; seen[3] = (uintptr_t)b; seen[4] = c; nseen = 5; }
/* tirol_window_list_v1.entry: 9 args + 2 = 11, spills to the stack */
static void f_entry(void *d, void *p, uint32_t n, int32_t pid, int32_t layer, int32_t x,
		    int32_t y, int32_t w, int32_t h, uint32_t on, const char *title)
{
	seen[0] = (uintptr_t)d; seen[1] = (uintptr_t)p; seen[2] = n; seen[3] = (uint64_t)(int64_t)pid;
	seen[4] = (uint64_t)(int64_t)layer; seen[5] = (uint64_t)(int64_t)x; seen[6] = (uint64_t)(int64_t)y;
	seen[7] = (uint64_t)(int64_t)w; seen[8] = (uint64_t)(int64_t)h; seen[9] = on;
	seen[10] = (uintptr_t)title; nseen = 11;
}
/* worst case: 22 args with pointers and ints interleaved on the stack */
static void f_mix(void *d, void *p, int32_t a0, void *a1, int32_t a2, int32_t a3, void *a4,
		  uint32_t a5, int32_t a6, void *a7, int32_t a8, int32_t a9, uint32_t a10, void *a11,
		  int32_t a12, void *a13, int32_t a14, uint32_t a15, uint32_t a16, void *a17,
		  int32_t a18, int32_t a19)
{
	uint64_t v[] = { (uintptr_t)d, (uintptr_t)p, (uint64_t)(int64_t)a0, (uintptr_t)a1,
		(uint64_t)(int64_t)a2, (uint64_t)(int64_t)a3, (uintptr_t)a4, a5, (uint64_t)(int64_t)a6,
		(uintptr_t)a7, (uint64_t)(int64_t)a8, (uint64_t)(int64_t)a9, a10, (uintptr_t)a11,
		(uint64_t)(int64_t)a12, (uintptr_t)a13, (uint64_t)(int64_t)a14, a15, a16,
		(uintptr_t)a17, (uint64_t)(int64_t)a18, (uint64_t)(int64_t)a19 };
	memcpy(seen, v, sizeof v);
	nseen = 22;
}

static ffi_type *type_of(char c)
{
	return c == 'i' ? &ffi_type_sint32 : c == 'u' ? &ffi_type_uint32 : &ffi_type_pointer;
}

static void run(const char *sig, void (*fn)(void))
{
	ffi_type *t[24];
	void *av[24];
	int32_t iv[24];
	uint32_t uv[24];
	void *pv[24];
	uint64_t want[24];
	ffi_cif cif;
	int n = (int)strlen(sig);

	for (int i = 0; i < n; i++) {
		t[i] = type_of(sig[i]);
		iv[i] = -1000 - i * 7919;              /* negative: sign extension matters */
		uv[i] = 0xf0000000u + (uint32_t)i;      /* high bit set */
		pv[i] = (void *)(uintptr_t)(0x7f0000001000ull + (uint64_t)i * 0x1111);
		if (sig[i] == 'i') { av[i] = &iv[i]; want[i] = (uint64_t)(int64_t)iv[i]; }
		else if (sig[i] == 'u') { av[i] = &uv[i]; want[i] = uv[i]; }
		else { av[i] = &pv[i]; want[i] = (uintptr_t)pv[i]; }
	}
	CHECK(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, (unsigned)n, &ffi_type_void, t) == FFI_OK);
	memset(seen, 0, sizeof seen);
	nseen = 0;
	ffi_call(&cif, fn, NULL, av);
	CHECK(nseen == n);
	for (int i = 0; i < n; i++)
		if (seen[i] != want[i]) {
			printf("FAIL %s arg %d: got %#llx want %#llx\n", sig, i,
			       (unsigned long long)seen[i], (unsigned long long)want[i]);
			fails++;
		}
	printf("%s %s\n", fails ? "FAIL" : "ok", sig);
}

int main(int argc, char **argv)
{
	if (argc == 3 && !strcmp(argv[1], "layout")) {
		const char *sig = argv[2];
		ffi_type *t[24];
		void *av[24];
		uint64_t zero = 0;
		int off[24], n = (int)strlen(sig);
		struct x02_ffi_frame f;

		for (int i = 0; i < n; i++) { t[i] = type_of(sig[i]); av[i] = &zero; }
		if (x02_ffi_layout(X02_FFI_DARWIN_ARM64, (unsigned)n, t, av, &f, off) < 0)
			return 1;
		for (int i = 0; i < n; i++)
			if (off[i] >= 0)
				printf("%d\n", off[i]);
		return 0;
	}
	ffi_type *bad[1] = { &ffi_type_void };
	ffi_cif cif;
	CHECK(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 1, &ffi_type_void, bad) != FFI_OK);   /* negative */
	CHECK(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 0, &ffi_type_sint32, bad) != FFI_OK); /* negative */
	run("pp", (void (*)(void))f2);
	run("ppipu", (void (*)(void))f_ipi);
	run("ppuiiiiiiup", (void (*)(void))f_entry);
	run("ppipiipuipiiupipiuupii", (void (*)(void))f_mix);
	printf("%s\n", fails ? "MINFFI FAIL" : "MINFFI PASS");
	return fails != 0;
}
