	.section __TEXT,__text,regular,pure_instructions
	.p2align 3
.globl _stub
_stub:
	mov w0, #0x7
	ret
.globl _unused_stub
_unused_stub:
	mov w0, #0x1234
	ret
	.subsections_via_symbols
