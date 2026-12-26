	.section __TEXT,__text,regular,pure_instructions
	.p2align 3
	.quad 0x1122334455667788
	.quad 0x99aabbccddeeff15
.globl _table_and_code
_table_and_code:
	mov w0, #0x2a
	ret
