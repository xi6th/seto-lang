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

.section .note.GNU-stack,"",@progbits
