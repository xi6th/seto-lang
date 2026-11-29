#include <stdio.h>
#include <stdlib.h>
typedef struct { long n; } C;
__attribute__((noinline)) void add(C*c,long k){ if(__builtin_add_overflow(c->n,k,&c->n)) abort(); }
int main(){ C c={0}; for(long i=0;i<30000000;i++) add(&c,i%5); printf("%ld\n",c.n); }
