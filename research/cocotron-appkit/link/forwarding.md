# AppKit without generic stub forwarding

The combined host link reached NSStubSignatureForSelector after the
accessibility server was added. The excluded NSStubForwarding.m assumes
an object result and object arguments for unknown selectors. It cannot
describe arbitrary scalar or structure returns. Keep that helper out.

Use the [baseline and pinned Ghostty ARM64 slice](README.md) and LLVM
21.1.8. Use fresh scratch outside the source tree.

```sh
python3 -IB link/forwarding.py "$scratch/src" "$scratch/work" "$thin" "$scratch/forward"
```

This opt-in variant omits 17 units, including the media browser that
logs instead of showing a panel and the placeholder chooser classes.
It rebuilds 20 mixed units from the pinned darling-cocotron sources in
scratch, removing only standalone NS_STUB_FORWARDING invocations.
Methods inherited from superclasses still apply. Unhandled selectors
can now raise exceptions. This does not implement missing methods or
establish that every retained class works.

Use AppKit.inputs in place of the original 414 objects, keeping any
later additions. Alternatively drop the object names in omit.txt and
replace the 20 objects by matching basename. Never add both sets.
Upstream code and derived artifacts stay outside the repository.

AppKit 3228f3f0 has 397 objects, 5,392 direct exports and 1,055 flat
imports. It loses 52 exports. Both forwarding helpers, two CAOpenGLLayer
references and the NSTextAttachment metaclass reference disappear.
All other bindings must match. Ghostty still finds 84 direct names and
two re-exported keys, with six weak names absent. This is a host
diagnostic only. Do not stage it in the guest.
