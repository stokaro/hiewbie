// Cases of experiments/explain for AArch64. MIT license, written for hiewbie.
// A label q_NAME is the cursor of case NAME. A label f_NAME_FACT begins the evidence of a fact,
// which ends at the next label.
    .text

    .type check_key, %function
check_key:
    cbz x0, .Lkey_no
f_check_key_expected:
    adr x1, key_text
.Lkey_loop:
f_check_key_load:
    ldrb w2, [x0], #1
    ldrb w3, [x1], #1
f_check_key_compare:
    cmp w2, w3
q_check_key:
    b.ne .Lkey_no
    cbnz w2, .Lkey_loop
f_check_key_yes:
    mov w0, #1
    ret
.Lkey_no:
f_check_key_no:
    mov w0, #0
    ret
    .size check_key, . - check_key
f_check_key_text:
key_text: .asciz "HB-2027-KEY"
    .balign 4

    .type sum_table, %function
sum_table:
f_sum_table_start:
    mov w0, #0
    adr x1, table
f_sum_table_count:
    mov w2, #5
.Lsum:
f_sum_table_add:
    ldr w3, [x1], #4
    add w0, w0, w3
f_sum_table_flags:
    subs w2, w2, #1
q_sum_table:
    b.ne .Lsum
    ret
    .size sum_table, . - sum_table
f_sum_table_data:
table: .long 3, 5, 8, 13, 21

    .type dispatch, %function
dispatch:
f_dispatch_bound:
    cmp w0, #2
    b.hi .Lother
f_dispatch_base:
    adr x1, jumps
f_dispatch_entry:
    ldrsw x2, [x1, w0, uxtw #2]
    add x1, x1, x2
q_dispatch:
    br x1
.Lzero:
    mov w0, #10
    ret
.Lone:
    mov w0, #20
    ret
.Ltwo:
    mov w0, #30
    ret
.Lother:
    mov w0, #-1
    ret
    .size dispatch, . - dispatch
f_dispatch_table:
jumps: .long .Lzero - jumps, .Lone - jumps, .Ltwo - jumps

    .type open_log, %function
open_log:
    stp x29, x30, [sp, #-16]!
f_open_log_name:
    adr x0, log_name
f_open_log_mode:
    adr x1, log_mode
q_open_log:
    bl fopen
f_open_log_check:
    cbz x0, .Lno_log
f_open_log_store:
    str x0, [x19, #24]
f_open_log_store_end:
    mov w0, #0
    ldp x29, x30, [sp], #16
    ret
.Lno_log:
    mov w0, #-2
    ldp x29, x30, [sp], #16
    ret
    .size open_log, . - open_log
f_open_log_name_text:
log_name: .asciz "/var/log/agent.log"
f_open_log_mode_text:
log_mode: .asciz "ab"
f_open_log_mode_text_end:
    .balign 4

    .type far_value, %function
far_value:
f_far_value_mask:
    mov w8, #0x5a
f_far_value_mask_end:
    mov w4, #0
    .irp n, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12
    ldr w5, [x1, #4 * \n]
    add w4, w4, w5
    ror w4, w4, #29
    .endr
    cbz x2, .Lfar_end
f_far_value_load:
    ldrb w9, [x0]
q_far_value:
    eor w9, w9, w8
f_far_value_store:
    strb w9, [x0]
f_far_value_store_end:
.Lfar_end:
    ret
    .size far_value, . - far_value

    .type over_data, %function
over_data:
f_over_data_jump:
    b .Lafter
f_over_data_bytes:
    .word 0x12345678, 0xd503201f
.Lafter:
f_over_data_value:
    mov w1, w0
q_over_data:
    lsl w0, w1, #4
    ret
    .size over_data, . - over_data

    .type unknown_call, %function
unknown_call:
    stp x29, x30, [sp, #-16]!
f_unknown_call_object:
    ldr x8, [x0]
f_unknown_call_argument:
    mov w1, #7
    ldr x8, [x8, #32]
q_unknown_call:
    blr x8
    ldp x29, x30, [sp], #16
    ret
    .size unknown_call, . - unknown_call

    .type large, %function
large:
f_large_key:
    ldr w8, [x0, #8]
f_large_key_end:
    mov w4, #0
    .rept 60
    ldr w5, [x1], #4
    add w4, w4, w5
    tbz w5, #7, 1f
    eor w4, w4, #0x1c
1:  ror w4, w4, #29
    .endr
f_large_check:
    ldr w10, [x0, #12]
    cmp w10, w8
    b.lo .Llarge_short
f_large_check_end:
    ldr w9, [x2]
q_large:
    sub w9, w9, w8
f_large_store:
    str w9, [x2]
f_large_store_end:
    mov w0, w4
    ret
.Llarge_short:
f_large_short:
    mov w0, #-1
    ret
    .size large, . - large

// The body of the library function is not a part of the question.
    .type fopen, %function
fopen:
    ret
    .size fopen, . - fopen
