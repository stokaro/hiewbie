# Cases of experiments/explain for x86-64. MIT license, written for hiewbie.
# A label q_NAME is the cursor of case NAME. A label f_NAME_FACT begins the evidence of a fact,
# which ends at the next label.
    .intel_syntax noprefix
    .text

    .type check_key, @function
check_key:
    test rdi, rdi
    je .Lkey_no
f_check_key_expected:
    lea rsi, [rip + key_text]
.Lkey_loop:
f_check_key_load:
    mov al, byte ptr [rdi]
    mov dl, byte ptr [rsi]
    inc rdi
    inc rsi
f_check_key_compare:
    cmp al, dl
q_check_key:
    jne .Lkey_no
    test al, al
    jne .Lkey_loop
f_check_key_yes:
    mov eax, 1
    ret
.Lkey_no:
f_check_key_no:
    xor eax, eax
    ret
    .size check_key, . - check_key
f_check_key_text:
key_text: .asciz "HB-2027-KEY"
    .balign 4, 0xcc

    .type sum_table, @function
sum_table:
f_sum_table_start:
    xor eax, eax
    lea rcx, [rip + table]
f_sum_table_count:
    mov edx, 5
.Lsum:
f_sum_table_add:
    add eax, dword ptr [rcx]
    add rcx, 4
f_sum_table_flags:
    dec edx
q_sum_table:
    jne .Lsum
    ret
    .size sum_table, . - sum_table
    .balign 4, 0xcc
f_sum_table_data:
table: .long 3, 5, 8, 13, 21

    .type dispatch, @function
dispatch:
f_dispatch_bound:
    cmp edi, 2
    ja .Lother
f_dispatch_base:
    lea rdx, [rip + jumps]
f_dispatch_entry:
    movsxd rax, dword ptr [rdx + rdi*4]
    add rax, rdx
q_dispatch:
    jmp rax
.Lzero:
    mov eax, 10
    ret
.Lone:
    mov eax, 20
    ret
.Ltwo:
    mov eax, 30
    ret
.Lother:
    mov eax, -1
    ret
    .size dispatch, . - dispatch
    .balign 4, 0xcc
f_dispatch_table:
jumps: .long .Lzero - jumps, .Lone - jumps, .Ltwo - jumps

    .type open_log, @function
open_log:
    sub rsp, 8
f_open_log_name:
    lea rdi, [rip + log_name]
f_open_log_mode:
    lea rsi, [rip + log_mode]
q_open_log:
    call fopen
f_open_log_check:
    test rax, rax
    je .Lno_log
f_open_log_store:
    mov qword ptr [rbx + 24], rax
f_open_log_store_end:
    xor eax, eax
    add rsp, 8
    ret
.Lno_log:
    mov eax, -2
    add rsp, 8
    ret
    .size open_log, . - open_log
f_open_log_name_text:
log_name: .asciz "/var/log/agent.log"
f_open_log_mode_text:
log_mode: .asciz "ab"
    .balign 4, 0xcc

    .type far_value, @function
far_value:
f_far_value_mask:
    mov r8d, 0x5a
f_far_value_mask_end:
    mov rax, rsi
    .irp n, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12
    mov ecx, dword ptr [rsi + 4 * \n]
    add eax, ecx
    rol eax, 3
    .endr
    test rdx, rdx
    je .Lfar_end
f_far_value_load:
    mov r9b, byte ptr [rdi]
q_far_value:
    xor r9b, r8b
f_far_value_store:
    mov byte ptr [rdi], r9b
f_far_value_store_end:
.Lfar_end:
    ret
    .size far_value, . - far_value
    .balign 4, 0xcc

    .type over_data, @function
over_data:
f_over_data_jump:
    jmp .Lafter
f_over_data_bytes:
    .byte 0x48, 0xb8, 0x0f, 0x05, 0xe9, 0x00, 0x66
.Lafter:
f_over_data_value:
    mov eax, edi
q_over_data:
    shl eax, 4
    ret
    .size over_data, . - over_data
    .balign 4, 0xcc

    .type unknown_call, @function
unknown_call:
f_unknown_call_object:
    mov rax, qword ptr [rdi]
f_unknown_call_argument:
    mov esi, 7
q_unknown_call:
    call qword ptr [rax + 32]
    ret
    .size unknown_call, . - unknown_call
    .balign 4, 0xcc

    .type large, @function
large:
f_large_key:
    mov r8d, dword ptr [rdi + 8]
f_large_key_end:
    mov rax, rsi
    .rept 60
    mov ecx, dword ptr [rsi]
    add eax, ecx
    test ecx, 0x80
    je 1f
    xor eax, 0x1021
1:  rol eax, 3
    add rsi, 4
    .endr
f_large_check:
    cmp dword ptr [rdi + 12], r8d
    jb .Llarge_short
f_large_check_end:
    mov r9d, dword ptr [rdx]
q_large:
    sub r9d, r8d
f_large_store:
    mov dword ptr [rdx], r9d
f_large_store_end:
    ret
.Llarge_short:
f_large_short:
    mov eax, -1
    ret
    .size large, . - large
    .balign 4, 0xcc

# The body of the library function is not a part of the question.
    .type fopen, @function
fopen:
    ret
    .size fopen, . - fopen
