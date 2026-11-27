# Seto Script runtime, assembly layer: raw Linux x86-64 syscalls, no libc involved.
.intel_syntax noprefix
.text

# long rt_sys_write(long fd /*rdi*/, const char *buf /*rsi*/, long len /*rdx*/)
.globl rt_sys_write
rt_sys_write:
    mov eax, 1              # SYS_write
    syscall
    ret

# void rt_sys_exit(long code /*rdi*/)
.globl rt_sys_exit
rt_sys_exit:
    mov eax, 60             # SYS_exit
    syscall

.section .note.GNU-stack,"",@progbits
