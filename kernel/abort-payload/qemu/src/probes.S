.text
.global stub, missing, bad_reason, kill_self, non_dyld, bad_payload, fresh
// x19 points to an A06 page containing the write, payload and reason.
stub:
    mov x0, #2
    mov x1, x19
    mov x2, #21
    mov x16, #4
    svc #0x80
    b.cs failed
    cmp x0, #21
    b.ne failed
    mov x0, #6
    mov x1, #127
    b abort
missing:
    mov x0, #6
    mov x1, #4
    b abort
non_dyld:
    mov x0, #5
    mov x1, #127
abort:
    add x2, x19, #32
    mov x3, #4
    add x4, x19, #64
    b call_abort
bad_reason:
    mov x0, #6
    mov x1, #1
    mov x2, #0
    mov x3, #0
    mov x4, #-1
    b call_abort
bad_payload:
    mov x0, #6
    mov x1, #7
    add x2, x19, #4, lsl #12
    sub x2, x2, #2
    mov x3, #4
    add x4, x19, #64
call_abort:
    mov x5, #0
    mov x16, #521
    svc #0x80
failed:
    mov x0, #134
    b exit
kill_self:
    mov x16, #20
    svc #0x80
    mov x1, #8
    mov x2, #77
    add x3, x19, #32
    mov x4, #4
    add x5, x19, #64
    mov x6, #9
    mov x16, #520
    svc #0x80
    b failed
fresh:
    mov x0, #37
exit:
    mov x16, #1
    svc #0x80
    brk #0
