// Minimal ABI probe. Both addresses must resolve at link time.
.text
.globl _main
_main:
    mov w0, #0
    ret
.data
.quad _OBJC_CLASS_$_Object
.quad _OBJC_METACLASS_$_Object
