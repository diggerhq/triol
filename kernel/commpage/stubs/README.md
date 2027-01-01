# Stubs

- `USRSTACK_STUB` in `qemu/src/main.rs`: the loader's main-thread stack top, which `kern.usrstack64` reports. K10 has no loader; the real value comes from the layout profile at integration.
