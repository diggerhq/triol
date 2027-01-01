// Swift instance getter. Return an owned reference to the parameter itself.
// swift_retain accepts and returns the object in x0. Preserve Swift self (x20).
.text
.p2align 2
.globl "_$s10AppIntents15IntentParameterC14projectedValueACyxGvg"
"_$s10AppIntents15IntentParameterC14projectedValueACyxGvg":
    mov x0, x20
    b _swift_retain
