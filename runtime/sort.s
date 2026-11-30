# Seto runtime: sorting a list of integers. Hand-written, because the generic merge sort of the runtime calls a
# comparison function through a pointer for every comparison (about 20 comparisons per element for a million
# elements), and a list of numbers is the common thing to sort.
#
# rt_sort_words(data, n, signed): sort the n 64-bit words at data in increasing order, as signed numbers when
# `signed` is 1 and as unsigned ones when it is 0 (the two integer element kinds of a list). A least-significant-
# byte-first radix sort: eight passes, each a histogram of one byte, a prefix sum, and a stable scatter into a
# second buffer; a pass whose byte is the same for every number (the high bytes of small numbers) is skipped.
# For signed numbers the top byte is compared with its sign bit flipped. The caller uses it for n >= 64; it works
# for any n >= 1. It allocates a temporary buffer of n words with rt_alloc and frees it.
# Saves rbx, rbp and r12 to r15, keeps the stack 16-byte aligned for the calls (six pushes and 2056 bytes: the 256
# counters of 8 bytes and 8 for alignment).
.intel_syntax noprefix
.text

.globl rt_sort_words
.type rt_sort_words, @function
rt_sort_words:
    push rbx
    push r12
    push r13
    push r14
    push r15
    push rbp
    sub rsp, 2056
    mov r15, rdi                        # the list's own words (where the result must end up)
    mov rbx, rdi                        # the buffer the current pass reads
    mov r12, rsi                        # n
    mov r13d, edx                       # 1 for signed
    lea rdi, [rsi*8]
    call rt_alloc
    mov rbp, rax                        # the temporary buffer (freed at the end)
    mov r14, rax                        # the buffer the current pass writes
    xor r10d, r10d                      # the shift of this pass: 0, 8, ... 56
.Lsort_pass:
    xor r11d, r11d                      # the top byte of a signed number is compared with its sign flipped
    cmp r10d, 56
    jne .Lsort_nomask
    mov r11d, r13d
    shl r11d, 7                         # 0x80 for signed, 0 for unsigned
.Lsort_nomask:
    mov rdi, rsp                        # zero the 256 counters
    xor eax, eax
    mov ecx, 256
    rep stosq
    mov ecx, r10d                       # cl = the shift
    xor r8d, r8d
.Lsort_hist:                            # count the numbers per byte value
    mov rax, [rbx + r8*8]
    shr rax, cl
    and eax, 255
    xor eax, r11d
    inc qword ptr [rsp + rax*8]
    inc r8
    cmp r8, r12
    jb .Lsort_hist
    mov rax, [rbx]                      # if one byte value holds all n numbers this pass changes nothing
    shr rax, cl
    and eax, 255
    xor eax, r11d
    cmp [rsp + rax*8], r12
    je .Lsort_next
    xor eax, eax                        # exclusive prefix sums: counter[d] becomes the first slot for byte d
    xor r8d, r8d
.Lsort_prefix:
    mov rdx, [rsp + rax*8]
    mov [rsp + rax*8], r8
    add r8, rdx
    inc eax
    cmp eax, 256
    jb .Lsort_prefix
    xor r8d, r8d
.Lsort_scatter:                         # move every number to the next free slot of its byte value (stable)
    mov rax, [rbx + r8*8]
    mov rdx, rax
    shr rdx, cl
    and edx, 255
    xor edx, r11d
    mov r9, [rsp + rdx*8]
    mov [r14 + r9*8], rax
    inc r9
    mov [rsp + rdx*8], r9
    inc r8
    cmp r8, r12
    jb .Lsort_scatter
    xchg rbx, r14                       # the pass wrote into r14: it becomes the source
.Lsort_next:
    add r10d, 8
    cmp r10d, 64
    jb .Lsort_pass
    cmp rbx, r15
    je .Lsort_free
    mov rdi, r15                        # the result is in the temporary buffer: copy it back
    mov rsi, rbx
    lea rdx, [r12*8]
    call rt_mem_copy
.Lsort_free:
    mov rdi, rbp
    call rt_free
    add rsp, 2056
    pop rbp
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.size rt_sort_words, . - rt_sort_words

.section .note.GNU-stack,"",@progbits
