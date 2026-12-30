// Tiny AArch64 host for the offline CPU to GPU round trip.
// The registration record is a placeholder. No CUDA runtime is linked.
.text
.global sample_count
.type sample_count, %function
sample_count:
    add w0, w0, #1
    ret
.size sample_count, . - sample_count

.section .nvFatBinSegment,"a",%progbits
.balign 8
.long 0x466243b1,1
.quad 0,0
.section .nv_fatbin,"a",%progbits
.balign 8
.incbin "sass.fatbin"
.zero 8
.incbin "nv-size.fatbin"
.section .note.GNU-stack,"",%progbits
