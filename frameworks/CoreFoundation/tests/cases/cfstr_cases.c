/* Constant CFString cases for the layout vector. Original test input (R03).
   Built with clang -target arm64-apple-macos13 -c; no SDK needed. */
typedef const struct __CFString *CFStringRef;
#define CFSTR(s) ((CFStringRef)__builtin___CFStringMakeConstantString("" s ""))

CFStringRef cf_case_ascii(void)   { return CFSTR("hello, world"); }
CFStringRef cf_case_empty(void)   { return CFSTR(""); }
CFStringRef cf_case_long(void)    { return CFSTR("The quick brown fox jumps over the lazy dog 0123456789 ~!@#$%^&*()_+{}|:<>?"); }
CFStringRef cf_case_latin1(void)  { return CFSTR("caf\u00e9"); }
CFStringRef cf_case_cjk(void)     { return CFSTR("\u65e5\u672c\u8a9e"); }
CFStringRef cf_case_astral(void)  { return CFSTR("a\U0001F600b"); }
CFStringRef cf_case_escapes(void) { return CFSTR("tab\tnl\nquote\"bs\\"); }
