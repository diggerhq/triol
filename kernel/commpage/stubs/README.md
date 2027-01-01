# Stubs

- `f02.rs`: stands in for F02's sysctl table (`tirol_vmapi::sysctl::by_name`, kernel/vmapi, PR #43, unmerged when K10 was written). It answers only the names K10's tests and guest ask, with F02's types. Replace it with the real table once F02 merges: implement `sysctl::Base` for it.
- `USRSTACK_STUB` in `qemu/src/main.rs`: the loader's main-thread stack top, which `kern.usrstack64` reports. K10 has no loader; the real value comes from the layout profile at integration.
