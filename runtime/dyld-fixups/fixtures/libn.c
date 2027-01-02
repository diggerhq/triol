/* One of 17 small libraries, so ordinals above 15 need the ULEB ordinal opcode. */
#define CAT2(a, b) a##b
#define CAT(a, b) CAT2(a, b)
int CAT(f, N)(void) { return N; }
