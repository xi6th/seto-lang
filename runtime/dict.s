# Seto runtime: dictionary hashing and lookup. Hand-written, because every d[k], `k in d` and d[k] = v goes through
# rt_dict_find, and the compiled version spent most of its time in the call to a generic key comparison and, for
# strings, in a byte-at-a-time multiply chain for the hash.
#
#   rt_hash_key(tag, key)    the hash of an integer, bool or string key
#   rt_dict_find(d, key)     the entry index of key in d, or -1 (the probe loop, with the hash and the key
#                            comparison inlined for integer, bool and string keys)
#
# The hash is specified in Seto: hash_key_ref in runtime/core/dict.seto (the Seto definition) and
# tests/runtime/asm_dict.seto checks the assembly against it, and rt_dict_find against rt_dict_find_slow (the
# Seto probe loop, which is also what runs for the key types that are not handled here: float and the heap types).
# A string hashes eight bytes at a time (the last partial word overlaps the one before it), then the same final
# mix as an integer. The table only stores entry numbers, so the hash can be anything that spreads keys well
# (the entries stay in insertion order).
#
# Dict layout (runtime/core/dict.seto): +24 key tag (0 int, 1 uint, 3 bool, 4 str), +40 the implementation block:
# +0 keys, +8 values, +24 table (words: -1 empty, -2 deleted, else an entry index), +48 table size (a power of two,
# 0 while there is none). Linear probing.

.intel_syntax noprefix
.text

# The final mix of the hash: rax = fmix64(rax). Clobbers rcx.
.macro HASH_MIX
    mov rcx, rax
    shr rcx, 33
    xor rax, rcx
    movabs rcx, 0xff51afd7ed558ccd
    imul rax, rcx
    mov rcx, rax
    shr rcx, 33
    xor rax, rcx
    movabs rcx, 0xc4ceb9fe1a85ec53
    imul rax, rcx
    mov rcx, rax
    shr rcx, 33
    xor rax, rcx
.endm

# Local leaf: rax = the hash of the rsi bytes at rdi. Clobbers rcx, rdx, r8, rdi.
.Lhash_bytes:
    movabs rax, 0x9E3779B97F4A7C15
    xor rax, rsi                        # the length is part of the hash
    movabs r8, 0xFF51AFD7ED558CCD
    mov rdx, rsi                        # bytes left
.Lhb_loop:
    cmp rdx, 8
    jb .Lhb_tail
    xor rax, [rdi]
    imul rax, r8
    mov rcx, rax
    shr rcx, 29
    xor rax, rcx
    add rdi, 8
    sub rdx, 8
    jmp .Lhb_loop
.Lhb_tail:
    test rdx, rdx
    jz .Lhb_done
    cmp rsi, 8
    jb .Lhb_small
    mov rcx, [rdi + rdx - 8]            # the last eight bytes of the string (overlapping the previous word)
    jmp .Lhb_fin
.Lhb_small:                             # fewer than 8 bytes in all (rdi is the start of the string)
    cmp rsi, 4
    jb .Lhb_tiny
    mov ecx, [rdi]                      # 4 to 7: the first four and the last four bytes
    mov edx, [rdi + rsi - 4]
    shl rdx, 32
    or rcx, rdx
    jmp .Lhb_fin
.Lhb_tiny:                              # 1 to 3: the first, the middle and the last byte
    movzx ecx, byte ptr [rdi]
    mov rdx, rsi
    shr rdx, 1
    movzx edx, byte ptr [rdi + rdx]
    shl edx, 8
    or ecx, edx
    movzx edx, byte ptr [rdi + rsi - 1]
    shl edx, 16
    or ecx, edx
.Lhb_fin:
    xor rax, rcx
    movabs rcx, 0xC4CEB9FE1A85EC53
    imul rax, rcx
    mov rcx, rax
    shr rcx, 29
    xor rax, rcx
.Lhb_done:
    HASH_MIX
    ret

# unsigned long rt_hash_key(long tag rdi, long key rsi)
.globl rt_hash_key
.type rt_hash_key, @function
rt_hash_key:
    cmp rdi, 4
    je .Lhk_str
    mov rax, rsi                        # an integer or a bool: the mix of its value
    HASH_MIX
    ret
.Lhk_str:
    lea rdi, [rsi + 24]
    mov rsi, [rsi + 16]
    jmp .Lhash_bytes
.size rt_hash_key, . - rt_hash_key

# long rt_dict_find(Dict *d rdi, long key rsi): the index of the entry for key, or -1. Integer, uint and bool keys
# (tags 0, 1, 3) are compared by value in a loop that uses only caller-saved registers; string keys (tag 4) hash
# inline and compare with rt_str_eq (the callee-saved registers rbx, r12 to r15 and rbp are pushed and popped, and
# the stack stays 16-byte aligned for the call). Every other key type is rt_dict_find_slow, the Seto version.
.globl rt_dict_find
.type rt_dict_find, @function
rt_dict_find:
    mov rax, [rdi + 40]                 # the implementation block
    mov rcx, [rax + 48]                 # table size
    test rcx, rcx
    jz .Ldf_nf                          # no table yet: nothing is there
    mov rdx, [rdi + 24]                 # key tag
    cmp rdx, 4
    je .Ldf_str
    cmp rdx, 2
    je .Ldf_slow                        # a float key compares as a float
    cmp rdx, 3
    ja .Ldf_slow                        # lists, objects, tuples, dicts as keys
    mov r8, [rax]                       # keys
    mov r9, [rax + 24]                  # table
    lea r10, [rcx - 1]                  # mask
    mov rax, rsi
    HASH_MIX
    and rax, r10
.Ldf_iloop:
    mov r11, [r9 + rax*8]
    cmp r11, -1
    je .Ldf_nf                          # an empty slot ends the probe
    jl .Ldf_inext                       # -2: deleted, keep going
    cmp rsi, [r8 + r11*8]
    je .Ldf_ifound
.Ldf_inext:
    inc rax
    and rax, r10
    jmp .Ldf_iloop
.Ldf_ifound:
    mov rax, r11
    ret
.Ldf_nf:
    mov rax, -1
    ret
.Ldf_slow:
    jmp rt_dict_find_slow

.Ldf_str:
    push rbx
    push r12
    push r13
    push r14
    push r15
    push rbp
    sub rsp, 8                          # six pushes and 8: the stack is 16-byte aligned at the calls
    mov rbx, rsi                        # the key (a string object)
    mov r12, [rax]                      # keys
    mov r13, [rax + 24]                 # table
    lea r14, [rcx - 1]                  # mask
    lea rdi, [rsi + 24]
    mov rsi, [rsi + 16]
    call .Lhash_bytes
    and rax, r14
    mov r15, rax                        # the slot being probed
.Ldf_sloop:
    mov rbp, [r13 + r15*8]
    cmp rbp, -1
    je .Ldf_snf
    jl .Ldf_snext
    mov rdi, [r12 + rbp*8]              # the entry's key
    mov rax, [rdi + 16]
    cmp rax, [rbx + 16]
    jne .Ldf_snext                      # different lengths: not equal (and no call)
    mov rsi, rbx
    call rt_str_eq
    test eax, eax
    jnz .Ldf_sfound
.Ldf_snext:
    inc r15
    and r15, r14
    jmp .Ldf_sloop
.Ldf_sfound:
    mov rax, rbp
    jmp .Ldf_sret
.Ldf_snf:
    mov rax, -1
.Ldf_sret:
    add rsp, 8
    pop rbp
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.size rt_dict_find, . - rt_dict_find

.section .note.GNU-stack,"",@progbits
