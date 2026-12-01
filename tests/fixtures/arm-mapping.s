.syntax unified
.arch armv7-a
.text
.global _start
.arm
_start:
  rev r0, r1
  blx thumb_start
  b end_a32
end_a32:
  nop
.thumb
.thumb_func
.global thumb_start
thumb_start:
  ittee ne
  addne r0, r0, #1
  movne.w r1, #0x80
  lsreq r3, r3, #1
  beq.n 1f
1: nop
  nop
  .word 0xe7ffbf00
.arm
  nop
