# Seto Script runtime: the fast paths of the container accessors. Hand-written, because these are called
# for every `xs[i]`, `xs.append(v)` and `len(x)` of a program, and the compiled version of a three-line
# function costs a stack frame and a spill of every parameter (about twice the instructions). Each one
# does the common case inline and hands everything else to the Seto function of the same job, which has
# the full logic (a negative index, a full list, the error message). The compiler's code generator has
# no inlining yet; when it has, these can go.
#
# List layout (runtime/core/objects.seto): +16 length, +24 capacity, +40 pointer to the words.
# Strings and dicts keep their length at +16 too.
.intel_syntax noprefix
.text

# long rt_list_get(List *l, long i, long line)
.globl rt_list_get
rt_list_get:
    mov rax, [rdi + 16]
    cmp rsi, rax                        # unsigned: a negative or too large index goes the slow way
    jae .Lget_slow
    mov rax, [rdi + 40]
    mov rax, [rax + rsi*8]
    ret
.Lget_slow:
    jmp rt_list_get_slow                # same arguments; normalises a negative index or stops

# void rt_list_append(List *l, long v): v moves into the list
.globl rt_list_append
rt_list_append:
    mov rax, [rdi + 16]
    cmp rax, [rdi + 24]
    je .Lappend_grow
.Lappend_store:
    mov rcx, [rdi + 40]
    mov [rcx + rax*8], rsi
    inc rax
    mov [rdi + 16], rax
    ret
.Lappend_grow:
    push rdi                            # three pushes: rsp is 16-byte aligned again for the call
    push rsi
    push rax
    call rt_list_grow
    pop rax
    pop rsi
    pop rdi
    jmp .Lappend_store

# long rt_list_len(List *l), rt_str_len(Str *s), rt_dict_len(Dict *d)
.globl rt_list_len
.globl rt_str_len
.globl rt_dict_len
rt_list_len:
rt_str_len:
rt_dict_len:
    mov rax, [rdi + 16]
    ret

.section .note.GNU-stack,"",@progbits
