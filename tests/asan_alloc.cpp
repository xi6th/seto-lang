// Under AddressSanitizer the runtime's own allocator (runtime/core/mem.seto) would hide every heap
// block from the sanitizer. tests/asan.sh weakens the four entry points in the Seto runtime object
// and links this file, whose strong definitions forward them to malloc, so ASan sees (and checks)
// every block as before. Without libc there is no ASan: this is test infrastructure only.
#include <cstdlib>

extern "C" {
void *rt_alloc(long n) { return std::malloc(n > 0 ? (size_t)n : 1); }
void *rt_calloc(long count, long size) { return std::calloc((size_t)count, (size_t)size); }
void *rt_realloc(void *p, long n) { return std::realloc(p, n > 0 ? (size_t)n : 1); }
void rt_free(void *p) { std::free(p); }
}
