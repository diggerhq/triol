/* Stand-in for libSystem's loader hooks, so fixtures link without an SDK. */
void tirol_tlv_bootstrap(void) __asm__("__tlv_bootstrap");
void tirol_tlv_bootstrap(void) {}
void tirol_stub_binder(void) __asm__("dyld_stub_binder");
void tirol_stub_binder(void) {}
