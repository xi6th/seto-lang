# Seto Script runtime: the process entry point, for programs linked without libc (setoc --no-libc).
# This is the only hand-written assembly of the runtime; everything else is Seto (runtime/core/*.seto).
#
# The kernel enters here with the stack holding argc, the argv pointers, a NULL, the envp pointers and
# a NULL. rt_start (runtime/core/sys.seto) saves them, runs the program's `main` and exits.
.intel_syntax noprefix
.text

.globl _start
_start:
    xor ebp, ebp                    # the outermost frame
    mov rdi, [rsp]                  # argc
    lea rsi, [rsp + 8]              # argv
    lea rdx, [rsi + rdi*8 + 8]      # envp, right after argv's NULL
    and rsp, -16                    # 16-byte alignment at the call, as the System V ABI wants
    call rt_start
    ud2                             # rt_start never returns

.section .note.GNU-stack,"",@progbits
