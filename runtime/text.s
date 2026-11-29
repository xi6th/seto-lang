# Seto runtime: integer to decimal text. Hand-written, because the Seto version divides by ten once per digit
# (a 64-bit `div` takes 25 to 40 cycles) and every `print(i)`, `str(i)` and f-string with a number runs it.
# This one divides by 100 with a multiplication (the reciprocal of 100, two shifts and a multiply-subtract)
# and writes two digits at a time from a 200-byte table: about a third of the work per digit.
#
# A leaf routine with the ordinary System V convention; it clobbers rax, rcx, rdx, rsi, rdi, r8 and r9 only,
# uses no stack and needs no alignment. The Seto version is kept as the reference
# (u64_to_buf_ref in runtime/core/print.seto) and tests/runtime/asm_text.seto compares them.
#
#   char *rt_u64_to_buf(char *end rdi, unsigned long v rsi) -> rax
#       writes the decimal digits of v so that they end just before `end` (no NUL, no sign) and returns the
#       address of the first digit. v == 0 gives "0".
.intel_syntax noprefix
.text

.globl rt_u64_to_buf
.type rt_u64_to_buf, @function
rt_u64_to_buf:
    lea r8, [rip + .Ldigit_pairs]
    movabs r9, 0x28F5C28F5C28F5C3       # ceil(2^66 / 100): (v >> 2) * r9 >> 64 >> 2 == v / 100 for every u64
.Lu64_loop:
    cmp rsi, 100
    jb .Lu64_tail
    mov rax, rsi
    shr rax, 2
    mul r9                              # rdx = high half of (v >> 2) * r9
    shr rdx, 2                          # rdx = v / 100
    imul rcx, rdx, 100
    sub rsi, rcx                        # rsi = v % 100
    sub rdi, 2
    movzx eax, word ptr [r8 + rsi*2]
    mov [rdi], ax
    mov rsi, rdx
    jmp .Lu64_loop
.Lu64_tail:
    cmp rsi, 10
    jb .Lu64_one
    sub rdi, 2                          # 10..99: both digits from the table
    movzx eax, word ptr [r8 + rsi*2]
    mov [rdi], ax
    mov rax, rdi
    ret
.Lu64_one:
    dec rdi                             # 0..9: one digit
    add esi, 48
    mov [rdi], sil
    mov rax, rdi
    ret
.size rt_u64_to_buf, . - rt_u64_to_buf

# List *rt_str_split_ws(Str *s): the words of s, separated by runs of white space (bytes 9 to 13 and 32), as a new
# list of new strings; no empty words, and an empty list for a string with none. The scan is inline (no call per
# byte); each word is built with rt_mkstr and appended with rt_list_append. Saves rbx, r12 to r15 and keeps the
# stack aligned (five pushes) for the calls.
.globl rt_str_split_ws
.type rt_str_split_ws, @function
rt_str_split_ws:
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov rbx, rdi                        # s
    mov r13, [rdi + 16]                 # its length
    xor r12d, r12d                      # i
    mov edi, 4
    mov esi, 4
    call rt_list_new                    # (capacity 4, element tag 4: strings)
    mov r14, rax                        # the list
.Lsplit_skip:                           # skip white space
    cmp r12, r13
    jae .Lsplit_done
    movzx eax, byte ptr [rbx + r12 + 24]
    lea edx, [rax - 9]
    cmp edx, 4
    jbe .Lsplit_skip_next
    cmp eax, 32
    jne .Lsplit_word
.Lsplit_skip_next:
    inc r12
    jmp .Lsplit_skip
.Lsplit_word:
    mov r15, r12                        # the word starts here
.Lsplit_scan:
    inc r12
    cmp r12, r13
    jae .Lsplit_emit
    movzx eax, byte ptr [rbx + r12 + 24]
    lea edx, [rax - 9]
    cmp edx, 4
    jbe .Lsplit_emit
    cmp eax, 32
    jne .Lsplit_scan
.Lsplit_emit:
    lea rdi, [rbx + r15 + 24]
    mov rsi, r12
    sub rsi, r15
    call rt_mkstr
    mov rdi, r14
    mov rsi, rax
    call rt_list_append
    jmp .Lsplit_skip
.Lsplit_done:
    mov rax, r14
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.size rt_str_split_ws, . - rt_str_split_ws

# long rt_mem_find(const char *h rdi, long hn rsi, const char *nd rdx, long nn rcx): the index of the first place
# where the nn bytes at nd occur in the hn bytes at h, or -1; 0 when nn == 0. A needle of two bytes or more in a
# haystack with at least 16 possible starts is searched sixteen starts at a time: the bytes at h + s and at
# h + s + nn - 1 are compared with the first and the last byte of the needle (pcmpeqb), the two masks are ANDed,
# and only the starts that survive are checked in full, with rt_mem_cmp on the bytes between the two. The last
# block ends at the last possible start (it may overlap the block before; a start tested twice fails twice), so no
# load reaches past the end of the haystack. Everything else (short haystacks, one-byte needles) is a plain loop.
# Saves rbx, rbp and r12 to r15 (the checks are calls) and keeps the stack aligned. rt_mem_cmp clobbers xmm0-xmm2,
# so the two needle bytes are broadcast again after each call.
.macro BROADCAST_NEEDLE
    movzx eax, byte ptr [r12]           # the first byte of the needle in all 16 lanes of xmm1
    movd xmm1, eax
    punpcklbw xmm1, xmm1
    punpcklwd xmm1, xmm1
    pshufd xmm1, xmm1, 0
    movzx eax, byte ptr [r12 + r13 - 1] # the last byte in xmm2
    movd xmm2, eax
    punpcklbw xmm2, xmm2
    punpcklwd xmm2, xmm2
    pshufd xmm2, xmm2, 0
.endm

.globl rt_mem_find
.type rt_mem_find, @function
rt_mem_find:
    test rcx, rcx
    jz .Lfind_zero
    cmp rcx, rsi
    ja .Lfind_none                      # a needle longer than the haystack
    push rbx
    push r12
    push r13
    push r14
    push r15
    push rbp
    sub rsp, 8                          # six pushes and 8: aligned for the calls
    mov rbx, rdi                        # h
    mov r12, rdx                        # nd
    mov r13, rcx                        # nn
    mov r14, rsi
    sub r14, rcx                        # last = hn - nn, the last possible start
    cmp rcx, 1
    je .Lfind_scalar
    cmp r14, 15
    jb .Lfind_scalar                    # fewer than 16 starts: no block fits
    BROADCAST_NEEDLE
    xor r15d, r15d                      # s, the first start of the block
.Lfind_block:
    movdqu xmm0, [rbx + r15]
    pcmpeqb xmm0, xmm1
    lea rax, [rbx + r15]
    movdqu xmm3, [rax + r13 - 1]
    pcmpeqb xmm3, xmm2
    pand xmm0, xmm3
    pmovmskb ebp, xmm0                  # bit j: start s + j matches the first and the last byte
.Lfind_bits:
    test ebp, ebp
    jz .Lfind_next
    bsf eax, ebp
    lea ecx, [rbp - 1]
    and ebp, ecx                        # clear the lowest candidate
    mov [rsp], rax                      # j, kept across the call
    lea rdi, [rbx + r15 + 1]
    add rdi, rax                        # h + s + j + 1
    lea rsi, [r12 + 1]
    lea rdx, [r13 - 2]                  # the bytes between the first and the last
    call rt_mem_cmp
    test rax, rax
    mov rax, [rsp]
    jnz .Lfind_again
    add rax, r15
    jmp .Lfind_ret
.Lfind_again:
    BROADCAST_NEEDLE                    # rt_mem_cmp used xmm1 and xmm2
    jmp .Lfind_bits
.Lfind_next:
    lea rax, [r15 + 16]
    cmp rax, r14
    ja .Lfind_end                       # no start is left
    lea rdx, [r14 - 15]                 # the last block begins here
    mov r15, rax
    cmp rax, rdx
    jbe .Lfind_block
    mov r15, rdx
    jmp .Lfind_block
.Lfind_scalar:                          # a plain loop over the starts 0 .. last
    xor r15d, r15d
    movzx ebp, byte ptr [r12]
.Lfind_sloop:
    cmp r15, r14
    ja .Lfind_end
    cmp bpl, [rbx + r15]
    jne .Lfind_snext
    lea rdi, [rbx + r15]
    mov rsi, r12
    mov rdx, r13
    call rt_mem_cmp
    test rax, rax
    jz .Lfind_sfound
.Lfind_snext:
    inc r15
    jmp .Lfind_sloop
.Lfind_sfound:
    mov rax, r15
    jmp .Lfind_ret
.Lfind_end:
    mov rax, -1
.Lfind_ret:
    add rsp, 8
    pop rbp
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.Lfind_zero:
    xor eax, eax
    ret
.Lfind_none:
    mov rax, -1
    ret
.size rt_mem_find, . - rt_mem_find

.section .rodata
.Ldigit_pairs:
    .ascii "00010203040506070809"
    .ascii "10111213141516171819"
    .ascii "20212223242526272829"
    .ascii "30313233343536373839"
    .ascii "40414243444546474849"
    .ascii "50515253545556575859"
    .ascii "60616263646566676869"
    .ascii "70717273747576777879"
    .ascii "80818283848586878889"
    .ascii "90919293949596979899"

.section .note.GNU-stack,"",@progbits
