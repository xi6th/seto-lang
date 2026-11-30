# Seto runtime: the append paths of the output buffer (runtime/core/buf.seto). Hand-written, because join, f-strings,
# repr, replace and every other piece-by-piece text builder append through them, and the compiled version of a
# four-line function costs a frame and a spill of every parameter before it does any work. Each does the common
# case (the bytes fit in the room that is left) inline and jumps to the Seto function of the same job
# (rt_buf_append_slow, rt_buf_push8_slow), which grows the buffer, with the arguments untouched.
#
# A buffer is {data +0, len +8, cap +16}. Leaf routines: they clobber rax, rcx, rdx, rsi, rdi and flags, plus what
# rt_mem_copy clobbers (xmm0-xmm2), and use no stack.

.intel_syntax noprefix
.text

# void rt_buf_push8(Buf *b rdi, long c rsi): append the low byte of c.
.globl rt_buf_push8
.type rt_buf_push8, @function
rt_buf_push8:
    mov rax, [rdi + 8]
    cmp rax, [rdi + 16]
    je .Lpush8_slow                     # full: grow (the Seto code)
    mov rcx, [rdi]
    mov [rcx + rax], sil
    inc rax
    mov [rdi + 8], rax
    ret
.Lpush8_slow:
    jmp rt_buf_push8_slow
.size rt_buf_push8, . - rt_buf_push8

# void rt_buf_append(Buf *b rdi, const char *p rsi, long n rdx): append n bytes from p. A tail call into
# rt_mem_copy after the length is updated (p must not lie inside the buffer's own bytes, as before).
.globl rt_buf_append
.type rt_buf_append, @function
rt_buf_append:
    mov rax, [rdi + 8]
    lea rcx, [rax + rdx]
    cmp rcx, [rdi + 16]                 # unsigned: a negative n is the slow path's problem
    ja .Lappend_slow
    add rax, [rdi]                      # the first free byte
    mov [rdi + 8], rcx
    mov rdi, rax
    jmp rt_mem_copy                     # (dst rdi, src rsi, n rdx)
.Lappend_slow:
    jmp rt_buf_append_slow
.size rt_buf_append, . - rt_buf_append

# void rt_buf_append_str(Buf *b rdi, Str *s rsi): append the bytes of a string object.
.globl rt_buf_append_str
.type rt_buf_append_str, @function
rt_buf_append_str:
    mov rdx, [rsi + 16]
    add rsi, 24
    jmp rt_buf_append
.size rt_buf_append_str, . - rt_buf_append_str

.section .note.GNU-stack,"",@progbits
