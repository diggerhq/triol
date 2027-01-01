// CS_OPS_VALIDATION_CATEGORY must not silently succeed.
.text
mov x16, #169
mov x0, #0
mov x1, #17
mov x2, sp
mov x3, #0
svc #0x80
brk #0
