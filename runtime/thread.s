# Seto Script runtime: starting a thread. Hand-written, because the child of clone(2) wakes up on a
# stack that has no frame of the caller's, so it cannot be written as ordinary compiled code.
#
#   long rt_clone(void (*fn)(long), long arg, void *stack_top, long flags)
#
# Creates a thread running fn(arg) on the stack that ends at stack_top and returns its thread id (or
# -errno). When fn returns, only that thread ends. `flags` is passed to clone: for a thread of this
# process use CLONE_VM|CLONE_FS|CLONE_FILES|CLONE_SIGHAND|CLONE_THREAD|CLONE_SYSVSEM = 0x50F00, and
# add CLONE_PARENT_SETTID / CLONE_CHILD_CLEARTID with a futex word if the parent must wait for it.
.intel_syntax noprefix
.text

.globl rt_clone
rt_clone:
    and rdx, -16                  # the child's stack, 16-byte aligned
    sub rdx, 16
    mov [rdx], rdi                # fn and arg wait on the child's stack
    mov [rdx + 8], rsi
    mov rdi, rcx                  # clone(flags, child_stack, parent_tid, child_tid, tls)
    mov rsi, rdx
    xor edx, edx
    xor r10d, r10d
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

.section .note.GNU-stack,"",@progbits
