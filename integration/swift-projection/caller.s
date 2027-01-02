// SPDX-License-Identifier: Apache-2.0
// Bridge the object argument in x0 to Swift self in x20. The getter returns +1.
.text
.p2align 2
.globl _project_box
_project_box:
    stp x20,x30,[sp,#-16]!
    mov x20,x0
    mov x0,#0
    bl "_$s10AppIntents15IntentParameterC14projectedValueACyxGvg"
    ldp x20,x30,[sp],#16
    ret
.globl _main
_main:
    b _verify_projection
