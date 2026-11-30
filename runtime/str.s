# Seto runtime: string construction. Hand-written, because every concatenation, slice, split piece, number
# conversion and f-string builds strings through these three, and the compiled versions pay a stack frame and a
# spill of every parameter around three real calls. They are ordinary System V functions that call rt_alloc,
# rt_mem_copy and the live counter directly, keep the callee-saved registers they use (rbx, r12, r13 are pushed
# and popped) and keep the stack 16-byte aligned at each call. The Seto versions in runtime/core/print.seto and
# objects.seto (rt_str_alloc_ref, mkstr_ref, rt_str_concat_ref) are the reference that tests/runtime/asm_str.seto
# compares them with.
#
# Layout of a string (runtime/core/objects.seto): +0 reference count (1), +8 kind (1), +16 length, +24 the bytes,
# then a NUL byte that is not counted in the length.

.intel_syntax noprefix
.text

# Str *rt_str_alloc(long n): a new string of n bytes, contents not set (the NUL after them is); it counts as a
# live object. Callers fill in the bytes.
.globl rt_str_alloc
.type rt_str_alloc, @function
rt_str_alloc:
    push rbx
    mov rbx, rdi
    lea rdi, [rdi + 25]                 # 24 bytes of header, the bytes, the NUL
    call rt_alloc
    mov qword ptr [rax], 1
    mov qword ptr [rax + 8], 1
    mov [rax + 16], rbx
    mov byte ptr [rax + rbx + 24], 0
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Lstr_alloc_atomic
    inc qword ptr [rip + seto_g_LIVE]
    pop rbx
    ret
.Lstr_alloc_atomic:
    lock inc qword ptr [rip + seto_g_LIVE]
    pop rbx
    ret
.size rt_str_alloc, . - rt_str_alloc

# Str *rt_mkstr(const char *p, long n): a new string holding a copy of the n bytes at p.
.globl rt_mkstr
.type rt_mkstr, @function
rt_mkstr:
    push rbx
    push r12
    sub rsp, 8                          # three slots of 8: with the return address the stack is 16-byte aligned
    mov rbx, rdi                        # p
    mov r12, rsi                        # n
    mov rdi, rsi
    call rt_str_alloc
    mov rsi, rbx
    mov rbx, rax                        # the result
    lea rdi, [rax + 24]
    mov rdx, r12
    call rt_mem_copy                    # n == 0 is a no-op
    mov rax, rbx
    add rsp, 8
    pop r12
    pop rbx
    ret
.size rt_mkstr, . - rt_mkstr

# Str *rt_str_concat(Str *a, Str *b): a new string with the bytes of a followed by those of b (both borrowed).
.globl rt_str_concat
.type rt_str_concat, @function
rt_str_concat:
    push rbx
    push r12
    push r13                            # three pushes: the stack is 16-byte aligned for the calls
    mov rbx, rdi                        # a
    mov r12, rsi                        # b
    mov rdi, [rdi + 16]
    add rdi, [rsi + 16]                 # na + nb
    call rt_str_alloc
    mov r13, rax                        # the result
    lea rdi, [rax + 24]
    lea rsi, [rbx + 24]
    mov rdx, [rbx + 16]
    call rt_mem_copy
    mov rdx, [rbx + 16]
    lea rdi, [r13 + rdx + 24]
    lea rsi, [r12 + 24]
    mov rdx, [r12 + 16]
    call rt_mem_copy
    mov rax, r13
    pop r13
    pop r12
    pop rbx
    ret
.size rt_str_concat, . - rt_str_concat

# long rt_str_eq(Str *a, Str *b): 1 when the two strings have the same bytes, else 0. The lengths are compared
# first; then up to 16 bytes with two overlapping loads of 4, 8 or 16 bytes (every byte is covered), and longer
# strings 16 bytes at a time with SSE2 (pcmpeqb + pmovmskb) and a last overlapping 16. A leaf: clobbers rax, rcx,
# rdi, rsi, xmm0 and xmm1.
.globl rt_str_eq
.type rt_str_eq, @function
rt_str_eq:
    mov rcx, [rdi + 16]
    cmp rcx, [rsi + 16]
    jne .Lseq_ne
    add rdi, 24
    add rsi, 24
    cmp rcx, 16
    ja .Lseq_big
    cmp rcx, 8
    jae .Lseq_8
    cmp rcx, 4
    jae .Lseq_4
    test rcx, rcx
    jz .Lseq_eq
    movzx eax, byte ptr [rdi]           # 1..3 bytes: the first, the last and (for 3) the middle one
    cmp al, [rsi]
    jne .Lseq_ne
    movzx eax, byte ptr [rdi + rcx - 1]
    cmp al, [rsi + rcx - 1]
    jne .Lseq_ne
    cmp rcx, 3
    jne .Lseq_eq
    movzx eax, byte ptr [rdi + 1]
    cmp al, [rsi + 1]
    jne .Lseq_ne
    jmp .Lseq_eq
.Lseq_4:                                # 4..7 bytes: the first four and the last four (overlapping)
    mov eax, [rdi]
    cmp eax, [rsi]
    jne .Lseq_ne
    mov eax, [rdi + rcx - 4]
    cmp eax, [rsi + rcx - 4]
    jne .Lseq_ne
    jmp .Lseq_eq
.Lseq_8:                                # 8..16 bytes: the first eight and the last eight
    mov rax, [rdi]
    cmp rax, [rsi]
    jne .Lseq_ne
    mov rax, [rdi + rcx - 8]
    cmp rax, [rsi + rcx - 8]
    jne .Lseq_ne
    jmp .Lseq_eq
.Lseq_big:                              # more than 16 bytes
    movdqu xmm0, [rdi]
    movdqu xmm1, [rsi]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    cmp eax, 0xFFFF
    jne .Lseq_ne
    add rdi, 16
    add rsi, 16
    sub rcx, 16
    cmp rcx, 16
    ja .Lseq_big
    movdqu xmm0, [rdi + rcx - 16]       # the last 16 bytes of the string (they overlap what was compared)
    movdqu xmm1, [rsi + rcx - 16]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    cmp eax, 0xFFFF
    jne .Lseq_ne
.Lseq_eq:
    mov eax, 1
    ret
.Lseq_ne:
    xor eax, eax
    ret
.size rt_str_eq, . - rt_str_eq

# Obj *rt_obj_new(Desc *d rdi, long variant rsi, long n rdx): a new class instance or enum variant with n
# zeroed field words, to be filled in by __init__ (layout: +0 reference count 1, +8 kind from the descriptor,
# +16 the descriptor, +24 the variant, +32 the fields). It counts as a live object.
.globl rt_obj_new
.type rt_obj_new, @function
rt_obj_new:
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea rdi, [rdx*8 + 32]
    call rt_alloc
    mov qword ptr [rax], 1
    mov rcx, [rbx + 8]
    mov [rax + 8], rcx
    mov [rax + 16], rbx
    mov [rax + 24], r12
    xor ecx, ecx
.Lobjnew_zero:
    cmp rcx, r13
    jae .Lobjnew_done
    mov qword ptr [rax + rcx*8 + 32], 0
    inc rcx
    jmp .Lobjnew_zero
.Lobjnew_done:
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Lobjnew_atomic
    inc qword ptr [rip + seto_g_LIVE]
    jmp .Lobjnew_ret
.Lobjnew_atomic:
    lock inc qword ptr [rip + seto_g_LIVE]
.Lobjnew_ret:
    pop r13
    pop r12
    pop rbx
    ret
.size rt_obj_new, . - rt_obj_new

# Str *rt_str_from_int(long v rdi), rt_str_from_uint(unsigned long v rdi): the decimal text of v as a new string
# (str(i), and the {i} of an f-string). The digits are written into a 40-byte buffer on the stack by
# rt_u64_to_buf (runtime/text.s) and copied into the string, so no temporary heap block is allocated.
.globl rt_str_from_int
.type rt_str_from_int, @function
rt_str_from_int:
    mov rsi, rdi
    mov edx, 1                          # signed
    test rdi, rdi
    jns .Lfromint_go
    neg rsi                             # the magnitude (the smallest number negates to itself: 2^63 unsigned)
    jmp .Lfromint_go
.size rt_str_from_int, . - rt_str_from_int

.globl rt_str_from_uint
.type rt_str_from_uint, @function
rt_str_from_uint:
    mov rsi, rdi
    xor edx, edx                        # unsigned: never a minus sign
    jmp .Lfromint_go
.size rt_str_from_uint, . - rt_str_from_uint

.Lfromint_go:                           # rsi = the magnitude, edx = 1 when the value was negative-capable
    push rbx
    push r12
    sub rsp, 40                         # two pushes and 40: aligned for the calls; 32 bytes of digits at rsp
    xor ebx, ebx
    test edx, edx
    jz .Lfromint_digits
    cmp rdi, 0
    setl bl                             # rbx = 1 when the value is negative
.Lfromint_digits:
    lea rdi, [rsp + 32]                 # the digits end here
    call rt_u64_to_buf
    test ebx, ebx
    jz .Lfromint_copy
    dec rax
    mov byte ptr [rax], 45              # '-'
.Lfromint_copy:
    mov r12, rax                        # the first character
    lea rbx, [rsp + 32]
    sub rbx, rax                        # the length
    mov rdi, rbx
    call rt_str_alloc
    mov rbx, rax
    lea rdi, [rax + 24]
    mov rsi, r12
    mov rdx, [rax + 16]
    call rt_mem_copy
    mov rax, rbx
    add rsp, 40
    pop r12
    pop rbx
    ret

# Str *rt_fstr_join(long n rdi, Str **rev rsi): the concatenation of n strings that lie in REVERSE on the machine
# stack (rev[n-1] is the first piece); the pieces are borrowed. One allocation of the total length, then a copy of
# each piece.
.globl rt_fstr_join
.type rt_fstr_join, @function
rt_fstr_join:
    push rbx
    push r12
    push r13
    push r14
    push r15                            # five pushes: aligned for the calls
    mov rbx, rdi                        # n
    mov r12, rsi                        # rev
    xor r13d, r13d                      # the total length
    xor ecx, ecx
.Lfjoin_sum:
    cmp rcx, rbx
    jae .Lfjoin_alloc
    mov rax, [r12 + rcx*8]
    add r13, [rax + 16]
    inc rcx
    jmp .Lfjoin_sum
.Lfjoin_alloc:
    mov rdi, r13
    call rt_str_alloc
    mov r14, rax                        # the result
    lea r15, [rax + 24]                 # where the next piece goes
.Lfjoin_copy:
    test rbx, rbx
    jz .Lfjoin_done
    dec rbx                             # the pieces from rev[n-1] down to rev[0]
    mov rax, [r12 + rbx*8]
    mov rdx, [rax + 16]
    lea rsi, [rax + 24]
    mov rdi, r15
    add r15, rdx
    call rt_mem_copy
    jmp .Lfjoin_copy
.Lfjoin_done:
    mov rax, r14
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.size rt_fstr_join, . - rt_fstr_join

.section .note.GNU-stack,"",@progbits
