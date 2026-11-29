# Seto runtime: the hot paths of the allocator and the live-object counter. Hand-written, because every string,
# list and object of a program goes through them: the compiled version of the small-block path costs a stack
# frame, a spill of every parameter and a call per helper, and the live counter paid a locked add (about 20
# cycles) for every allocation and every drop even in a program with one thread.
#
# They are leaf routines with the ordinary System V convention (arguments in rdi, rsi; result in rax). They
# use no stack. The Seto code (runtime/core/mem.seto) keeps the complete logic as the slow path that these jump
# to for everything unusual, so the reference behaviour is the Seto code and a fast path only has to be right
# about the cases it takes.
#
# The globals they read are the Seto ones (the code generator names a global `seto_g_NAME`): THREADED (more
# than one thread exists: the free lists are locked), POISON (debug mode), FREE_LISTS (a pointer to 96 slots),
# LIVE (the live-object counter).

.intel_syntax noprefix
.text

# void rt_live_inc(void), rt_live_dec(void): one more / one fewer live heap object.
# One thread: a plain add. Several: a locked add, because two threads may count at the same time.
# Preserves every register except flags.
.globl rt_live_inc
.type rt_live_inc, @function
rt_live_inc:
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Llive_inc_atomic
    inc qword ptr [rip + seto_g_LIVE]
    ret
.Llive_inc_atomic:
    lock inc qword ptr [rip + seto_g_LIVE]
    ret
.size rt_live_inc, . - rt_live_inc

.globl rt_live_dec
.type rt_live_dec, @function
rt_live_dec:
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Llive_dec_atomic
    dec qword ptr [rip + seto_g_LIVE]
    ret
.Llive_dec_atomic:
    lock dec qword ptr [rip + seto_g_LIVE]
    ret
.size rt_live_dec, . - rt_live_dec

# void *rt_alloc(long n): a block of at least n bytes, 16-byte aligned, with the 16-byte header the Seto code
# describes (runtime/core/mem.seto). The fast path takes: n <= 1024, one thread (no lock), a block waiting on
# the class's free list. It pops the block, stamps the allocated tag, and counts it in debug mode (POISON).
# Everything else (a bigger request, several threads, an empty free list, a negative n) is rt_alloc_slow, the Seto
# version, entered with the same argument and nothing changed yet. Clobbers rax, rcx, rdx, rsi and flags.
.globl rt_alloc
.type rt_alloc, @function
rt_alloc:
    cmp rdi, 1024                       # unsigned: a negative n goes the slow way too
    ja .Lalloc_slow
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Lalloc_slow
    lea rcx, [rdi + 15]
    shr rcx, 4
    cmp rcx, 1
    adc rcx, -1                         # class = max((n + 15) / 16 - 1, 0)
    mov rdx, [rip + seto_g_FREE_LISTS]
    lea rdx, [rdx + rcx*8]              # the class's free-list slot
    mov rax, [rdx]
    test rax, rax
    jz .Lalloc_slow                     # empty: carve a fresh block (the Seto code)
    mov rsi, [rax]                      # the link word of the free block is the next block
    mov [rdx], rsi
    movabs rsi, 0xA110C8ED00000000      # TAG_ALLOC | class
    or rsi, rcx
    mov [rax - 8], rsi
    cmp qword ptr [rip + seto_g_POISON], 0
    jne .Lalloc_count
    ret
.Lalloc_count:                          # debug mode: the leak counters of rt_alloc_live_blocks / _bytes
    lock add qword ptr [rip + seto_g_LIVE_BLOCKS], 1
    mov rcx, [rax - 16]
    and rcx, -2
    lock add qword ptr [rip + seto_g_LIVE_BYTES], rcx
    ret
.Lalloc_slow:
    jmp rt_alloc_slow
.size rt_alloc, . - rt_alloc

# void rt_free(void *p): the fast path takes a small block (not a mapping of its own), one thread, no debug
# mode, and a valid allocated tag: it stamps the freed tag and pushes the block on its class's free list.
# A null pointer returns at once. Everything else, including the double-free and bad-pointer errors, is
# rt_free_slow (the Seto version), entered with nothing changed. Clobbers rax, rcx, rdx and flags.
.globl rt_free
.type rt_free, @function
rt_free:
    test rdi, rdi
    jz .Lfree_ret
    mov rax, [rdi - 8]                  # TAG | class
    mov rdx, rax
    shr rdx, 32
    cmp edx, 0xA110C8ED
    jne .Lfree_slow                     # not an allocated block: the Seto code stops with the message
    test byte ptr [rdi - 16], 1
    jnz .Lfree_slow                     # a block mapped on its own (munmap)
    cmp qword ptr [rip + seto_g_POISON], 0
    jne .Lfree_slow                     # debug mode: poison the memory and count it
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Lfree_slow                     # several threads: the free list is locked
    movzx eax, ax                       # class = the low 16 bits of the tag
    movabs rdx, 0xF4EEF4EE00000000      # TAG_FREE | class
    or rdx, rax
    mov [rdi - 8], rdx
    mov rdx, [rip + seto_g_FREE_LISTS]
    lea rdx, [rdx + rax*8]
    mov rcx, [rdx]                      # push: the block's first word links to the old head
    mov [rdi], rcx
    mov [rdx], rdi
.Lfree_ret:
    ret
.Lfree_slow:
    jmp rt_free_slow
.size rt_free, . - rt_free

# void rt_drop(Obj *p): destroy an owned heap value. Null and immortal values (reference count below zero: the
# literals the compiler emits) return at once. A string owns nothing, so it is counted out of the live-object
# counter and freed here (the jump to rt_free is a tail call); so is a class instance or enum value that has no
# __del__ and no field that holds a heap value (the tags in its variant descriptor say). Every other kind of
# object (a list, a tuple, a dict, an instance with a __del__ or with strings in it ...) is rt_drop_slow, the Seto
# version, entered with nothing changed (the checks only read). Clobbers rax, rcx, rdx and flags, plus what
# rt_free clobbers.
.globl rt_drop
.type rt_drop, @function
rt_drop:
    test rdi, rdi
    jz .Ldrop_ret
    mov rax, [rdi]
    test rax, rax
    js .Ldrop_ret
    mov rax, [rdi + 8]                  # the kind
    cmp rax, 1
    je .Ldrop_free                      # a string owns nothing
    cmp rax, 3
    je .Ldrop_obj
    cmp rax, 4
    jne .Ldrop_slow                     # lists, tuples, dicts, ... have things to release
.Ldrop_obj:                             # a class instance or an enum value: only when it owns no heap value
    mov rcx, [rdi + 16]                 # its descriptor
    cmp qword ptr [rcx + 56], 0
    jne .Ldrop_slow                     # it has a __del__ to run first
    mov rax, [rdi + 24]                 # its variant
    shl rax, 5
    add rax, [rcx + 24]                 # the variant descriptor (32 bytes each)
    mov rdx, [rax + 8]                  # number of fields
    mov rax, [rax + 24]                 # their tags
    test rdx, rdx
    jz .Ldrop_free
.Ldrop_fields:
    cmp qword ptr [rax], 4              # tags from 4 up are heap values that must be dropped too
    jae .Ldrop_slow
    add rax, 8
    dec rdx
    jnz .Ldrop_fields
.Ldrop_free:                            # nothing else to release: count it out and free the block
    cmp qword ptr [rip + seto_g_THREADED], 0
    jne .Ldrop_atomic
    dec qword ptr [rip + seto_g_LIVE]
    jmp rt_free
.Ldrop_atomic:
    lock dec qword ptr [rip + seto_g_LIVE]
    jmp rt_free
.Ldrop_ret:
    ret
.Ldrop_slow:
    jmp rt_drop_slow
.size rt_drop, . - rt_drop

.section .note.GNU-stack,"",@progbits
