# Seto Script runtime: threads. Hand-written, because the child of clone(2) wakes up on a stack that has
# no frame of the caller's, so it cannot be written as ordinary compiled code, and because the
# per-thread register (GS) cannot be reached from Seto.
#
#   long rt_clone(void (*fn)(long), long arg, void *stack_top, long flags, int *ctid)
#
# Creates a thread running fn(arg) on the stack that ends at stack_top and returns its thread id (or
# -errno). When fn returns, only that thread ends. `flags` is passed to clone: for a thread of this
# process use CLONE_VM|CLONE_FS|CLONE_FILES|SIGHAND|THREAD|SYSVSEM = 0x50F00. Add CLONE_CHILD_CLEARTID
# (0x200000) with `ctid` pointing at a 32-bit word that is non-zero before the call: the kernel stores 0
# in it when the thread has exited and wakes a futex waiting on it (FUTEX_WAIT without the PRIVATE
# flag), which is how a thread is joined. `ctid` is ignored unless the flags ask for it.
#
# rt_clone is a weak symbol so that the AddressSanitizer test build (tests/asan_alloc.cpp) can
# substitute a pthread-based one: ASan needs to know every thread.
#
# Per-thread storage ("thread local"): each thread points its GS base at a small block of its own
# (glibc and the kernel leave GS alone on x86-64 Linux, so this works with and without libc):
#
#   void rt_tls_install(void *block)         make `block` this thread's block
#   long rt_tls_load(long offset)            read the word at block + offset
#   void rt_tls_store(long offset, long v)   write the word at block + offset
.intel_syntax noprefix
.text

.weak rt_clone
rt_clone:
    and rdx, -16                  # the child's stack, 16-byte aligned
    sub rdx, 16
    mov [rdx], rdi                # fn and arg wait on the child's stack
    mov [rdx + 8], rsi
    mov rdi, rcx                  # clone(flags, child_stack, parent_tid, child_tid, tls)
    mov rsi, rdx
    mov r10, r8                   # child_tid: the futex word of CLONE_CHILD_CLEARTID
    xor edx, edx
    xor r8d, r8d
    mov eax, 56                   # SYS_clone
    syscall
    test rax, rax
    jnz 1f                        # the parent: rax is the child's id, or -errno
    xor ebp, ebp                  # the child: outermost frame
    mov rax, [rsp]
    mov rdi, [rsp + 8]
    call rax                      # fn(arg), with rsp 16-byte aligned at the call
    mov edi, eax
    mov eax, 60                   # SYS_exit: this thread only
    syscall
    ud2
1:
    ret

.globl rt_tls_install
rt_tls_install:
    mov rsi, rdi
    mov edi, 0x1001               # ARCH_SET_GS
    mov eax, 158                  # SYS_arch_prctl
    syscall
    ret

.globl rt_tls_load
rt_tls_load:
    mov rax, qword ptr gs:[rdi]
    ret

.globl rt_tls_store
rt_tls_store:
    mov qword ptr gs:[rdi], rsi
    ret

# rt_drop destroys a heap value; the channels call it for words nobody received. It lives with the
# objects (C++ today, Seto once ported) and that definition always wins over this weak do-nothing
# stand-in, which only lets runtime-mode programs, which have no objects, link without them.
.weak rt_drop
rt_drop:
    ret

.section .note.GNU-stack,"",@progbits
