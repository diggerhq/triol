#pragma once
#define SWI_SYSCALL 0x80
#define MACH_TRAP(name,number,args) .globl _##name %% .p2align 2 %% _##name: %% mov x16, number %% svc SWI_SYSCALL %% ret
