	.build_version macos, 12, 0
	.section	__TEXT,__text,regular,pure_instructions
	.globl	_f                              ; -- Begin function f
	.p2align	2
_f:                                     ; @f
	.cfi_startproc
; %bb.0:
	stp	x29, x30, [sp, #-16]!           ; 16-byte Folded Spill
	mov	x29, sp
	.cfi_def_cfa w29, 16
	.cfi_offset w30, -8
	.cfi_offset w29, -16
	mov	x8, x0
Lloh0:
	adrp	x0, _v@TLVPPAGE
Lloh1:
	ldr	x0, [x0, _v@TLVPPAGEOFF]
	ldr	x9, [x0]
	blr	x9
	ldr	w9, [x0]
	add	w9, w9, w2
	str	w9, [x0]
	fcvtzs	x10, d0
Lloh2:
	adrp	x0, _big@TLVPPAGE
Lloh3:
	ldr	x0, [x0, _big@TLVPPAGEOFF]
	ldr	x11, [x0]
	blr	x11
	ldrsb	x11, [x0, #3]
	madd	x8, x1, x8, x10
	add	x8, x8, w9, sxtw
	add	x0, x8, x11
	ldp	x29, x30, [sp], #16             ; 16-byte Folded Reload
	ret
	.loh AdrpLdr	Lloh2, Lloh3
	.loh AdrpLdr	Lloh0, Lloh1
	.cfi_endproc
                                        ; -- End function
	.section	__DATA,__thread_data,thread_local_regular
_big$tlv$init:                          ; @big
	.byte	1                               ; 0x1
	.space	99

	.section	__DATA,__thread_vars,thread_local_variables
	.globl	_big
_big:
	.quad	__tlv_bootstrap
	.quad	0
	.quad	_big$tlv$init

.tbss _v$tlv$init, 4, 2                 ; @v

	.globl	_v
_v:
	.quad	__tlv_bootstrap
	.quad	0
	.quad	_v$tlv$init

.subsections_via_symbols
