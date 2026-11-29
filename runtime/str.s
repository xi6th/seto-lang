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

.section .note.GNU-stack,"",@progbits
