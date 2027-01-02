// Original K08-2 arm64 test payload. Query into six disjoint stack buffers.
.text
sub sp, sp, #1, lsl #12
mov x4, sp
mov w5, #1
str w5, [x4, #20]
str w5, [x4, #28]
add x2, sp, #64
mov x3, #512
mov x16, #169
1:
mov x0, #0
mov x1, #0
svc #0x80
b.cs 2f
add x2, x2, #512
mov x0, #0
mov x1, #7
svc #0x80
b.cs 2f
add x2, x2, #512
mov x0, #0
mov x1, #16
svc #0x80
b.cs 2f
add x2, x2, #512
add x16, x16, #1
cmp x16, #170
b.eq 1b
mov x0, #0
mov x16, #1
svc #0x80
2:
mov x0, #1
mov x16, #1
svc #0x80
