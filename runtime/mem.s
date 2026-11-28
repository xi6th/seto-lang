# Seto Script runtime: the memory routines under memcpy, memmove, memset, memcmp and memchr. Hand-written
# SSE2 (x86-64 baseline), because these run for every string and list operation and the obvious
# instructions are slow: `rep movsb` and `rep stosb` take about 25 cycles to start (a string of ten
# bytes pays that on every copy), and `repe cmpsb` / `repne scasb` look at one byte at a time.
#
# Small sizes use two overlapping loads and two overlapping stores (every load happens before the first
# store, so overlapping regions are fine for the small cases of memmove too); medium sizes copy 16
# bytes at a time; big ones (512 bytes and up) hand over to `rep movsb`, which is fast once it has
# started (a 64-byte unrolled SSE loop was measured and was slower).
#
# They are leaf routines with their own convention, called by the compiler's memory intrinsics (which have
# already put the arguments in rdi, rsi and rdx): they clobber rax, rcx, rdx, rsi, rdi and xmm0-xmm2 and
# nothing else, use no stack and need no alignment.
#
#   rt_mem_copy(dst rdi, src rsi, n rdx)          the regions must not overlap
#   rt_mem_move(dst rdi, src rsi, n rdx)          overlap is fine
#   rt_mem_set(dst rdi, byte esi, n rdx)
#   rt_mem_cmp(a rdi, b rsi, n rdx) -> rax        0, or the difference of the first two bytes that differ
#   rt_mem_chr(p rdi, byte esi, n rdx) -> rax     the address of the first such byte, or 0
.intel_syntax noprefix
.text

.globl rt_mem_copy
rt_mem_copy:
    cmp rdx, 16
    jbe .Lcp_small
    cmp rdx, 32
    ja .Lcp_medium
    movdqu xmm0, [rsi]                  # 17..32: two overlapping 16-byte moves
    movdqu xmm1, [rsi + rdx - 16]
    movdqu [rdi], xmm0
    movdqu [rdi + rdx - 16], xmm1
    ret
.Lcp_medium:
    cmp rdx, 512
    jae .Lcp_big
    movdqu xmm1, [rsi + rdx - 16]       # 33..511: 16 bytes at a time, then the last 16 (overlapping)
    mov rcx, rdx
.Lcp_loop:
    movdqu xmm0, [rsi]
    movdqu [rdi], xmm0
    add rsi, 16
    add rdi, 16
    sub rcx, 16
    cmp rcx, 16
    ja .Lcp_loop
    movdqu [rdi + rcx - 16], xmm1
    ret
.Lcp_big:
    mov rax, rdi                        # n >= 512: copy a head so that dst is 64-byte aligned, then rep movsb
    neg rax                             # (measured: this matches glibc's memcpy for 40 KB, a bare rep movsb
    and eax, 63                         # is about 10% slower). The regions do not overlap, so copying 64 bytes
    jz .Lcp_movsb                       # at dst and then advancing by less is harmless.
    movdqu xmm0, [rsi]
    movdqu xmm1, [rsi + 16]
    movdqu xmm2, [rsi + 32]
    movdqu [rdi], xmm0
    movdqu [rdi + 16], xmm1
    movdqu [rdi + 32], xmm2
    movdqu xmm0, [rsi + 48]
    movdqu [rdi + 48], xmm0
    add rsi, rax
    add rdi, rax
    sub rdx, rax
.Lcp_movsb:
    mov rcx, rdx
    rep movsb
    ret
.Lcp_small:
    cmp rdx, 8
    jae .Lcp_8
    cmp rdx, 4
    jae .Lcp_4
    test rdx, rdx
    jz .Lcp_done
    movzx eax, byte ptr [rsi]           # 1..3 bytes: first, last and (for 3) the middle one,
    movzx ecx, byte ptr [rsi + rdx - 1] # all loaded before the first store (memmove relies on it)
    cmp rdx, 3
    jne .Lcp_12
    movzx esi, byte ptr [rsi + 1]
    mov [rdi + 1], sil
.Lcp_12:
    mov [rdi], al
    mov [rdi + rdx - 1], cl
.Lcp_done:
    ret
.Lcp_4:                                 # 4..7
    mov eax, [rsi]
    mov ecx, [rsi + rdx - 4]
    mov [rdi], eax
    mov [rdi + rdx - 4], ecx
    ret
.Lcp_8:                                 # 8..16
    mov rax, [rsi]
    mov rcx, [rsi + rdx - 8]
    mov [rdi], rax
    mov [rdi + rdx - 8], rcx
    ret

.globl rt_mem_move
rt_mem_move:
    cmp rdx, 32
    jbe rt_mem_copy                     # small: all loads come before the stores
    cmp rdi, rsi
    jbe .Lmv_forward                    # dst below src: copying forward is safe
    lea rax, [rsi + rdx]
    cmp rdi, rax
    jae rt_mem_copy                     # dst beyond the end of src: no overlap
    movdqu xmm1, [rsi]                  # dst inside src: copy backward, 16 bytes at a time, head last
    mov rcx, rdx
.Lmv_loop:
    movdqu xmm0, [rsi + rcx - 16]
    movdqu [rdi + rcx - 16], xmm0
    sub rcx, 16
    cmp rcx, 16
    ja .Lmv_loop
    movdqu [rdi], xmm1
    ret
.Lmv_forward:                           # dst <= src, the regions may overlap
    cmp rdx, 512
    jb rt_mem_copy                      # the 16-byte loop reads ahead of what it writes: safe
    mov rcx, rdx                        # big: a plain rep movsb (the aligned head of rt_mem_copy would not be safe)
    rep movsb
    ret

.globl rt_mem_set
rt_mem_set:
    movzx eax, sil
    mov rcx, 0x0101010101010101
    imul rax, rcx                       # the byte in every lane of rax
    cmp rdx, 16
    jbe .Lst_small
    movq xmm0, rax
    punpcklqdq xmm0, xmm0
    cmp rdx, 32
    ja .Lst_medium
    movdqu [rdi], xmm0
    movdqu [rdi + rdx - 16], xmm0
    ret
.Lst_medium:
    cmp rdx, 512
    jae .Lst_big
    movdqu [rdi + rdx - 16], xmm0
    mov rcx, rdx
.Lst_loop:
    movdqu [rdi], xmm0
    add rdi, 16
    sub rcx, 16
    cmp rcx, 16
    ja .Lst_loop
    movdqu [rdi + rcx - 16], xmm0
    ret
.Lst_big:
    mov rcx, rdx                        # al still holds the byte
    rep stosb
    ret
.Lst_small:
    cmp rdx, 8
    jae .Lst_8
    cmp rdx, 4
    jae .Lst_4
    test rdx, rdx
    jz .Lst_done
    mov [rdi], al
    mov [rdi + rdx - 1], al
    cmp rdx, 3
    jb .Lst_done
    mov [rdi + 1], al
.Lst_done:
    ret
.Lst_4:
    mov [rdi], eax
    mov [rdi + rdx - 4], eax
    ret
.Lst_8:
    mov [rdi], rax
    mov [rdi + rdx - 8], rax
    ret

.globl rt_mem_cmp
rt_mem_cmp:
    cmp rdx, 16
    jb .Lcm_bytes
.Lcm_chunk:                             # n >= 16: 16 bytes at a time
    movdqu xmm0, [rdi]
    movdqu xmm1, [rsi]
    pcmpeqb xmm0, xmm1
    pmovmskb ecx, xmm0
    cmp ecx, 0xFFFF
    jne .Lcm_diff
    add rdi, 16
    add rsi, 16
    sub rdx, 16
    cmp rdx, 16
    jae .Lcm_chunk
    test rdx, rdx
    jz .Lcm_equal
    lea rdi, [rdi + rdx - 16]           # 1..15 left: compare the last 16 bytes again (they overlap)
    lea rsi, [rsi + rdx - 16]
    mov edx, 16
    jmp .Lcm_chunk
.Lcm_diff:
    not ecx
    bsf ecx, ecx                        # the first byte that differs
    movzx eax, byte ptr [rdi + rcx]
    movzx edx, byte ptr [rsi + rcx]
    sub rax, rdx
    ret
.Lcm_bytes:                             # fewer than 16 bytes
    test rdx, rdx
    jz .Lcm_equal
.Lcm_byte:
    movzx eax, byte ptr [rdi]
    movzx ecx, byte ptr [rsi]
    sub rax, rcx
    jnz .Lcm_ret
    inc rdi
    inc rsi
    dec rdx
    jnz .Lcm_byte
.Lcm_equal:
    xor eax, eax
.Lcm_ret:
    ret

.globl rt_mem_chr
rt_mem_chr:
    test rdx, rdx
    jz .Lch_none
    cmp rdx, 16
    jb .Lch_bytes
    movzx eax, sil
    movd xmm1, eax
    punpcklbw xmm1, xmm1
    punpcklwd xmm1, xmm1
    pshufd xmm1, xmm1, 0                # the byte in every lane
.Lch_chunk:
    movdqu xmm0, [rdi]
    pcmpeqb xmm0, xmm1
    pmovmskb ecx, xmm0
    test ecx, ecx
    jnz .Lch_found
    add rdi, 16
    sub rdx, 16
    cmp rdx, 16
    jae .Lch_chunk
    test rdx, rdx
    jz .Lch_none
    lea rdi, [rdi + rdx - 16]           # 1..15 left: look at the last 16 bytes again
    mov edx, 16
    jmp .Lch_chunk
.Lch_found:
    bsf ecx, ecx
    lea rax, [rdi + rcx]
    ret
.Lch_bytes:
    cmp byte ptr [rdi], sil
    je .Lch_here
    inc rdi
    dec rdx
    jnz .Lch_bytes
.Lch_none:
    xor eax, eax
    ret
.Lch_here:
    mov rax, rdi
    ret

.section .note.GNU-stack,"",@progbits
