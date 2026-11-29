#include <stdio.h>
#include <stdlib.h>
#define T(x) do{ if(__builtin_expect(x,0)) abort(); }while(0)
long fib(long n){ if(n<2) return n; long a,b,c; T(__builtin_sub_overflow(n,1L,&a)); T(__builtin_sub_overflow(n,2L,&b)); T(__builtin_add_overflow(fib(a),fib(b),&c)); return c; }
int main(){ printf("%ld\n", fib(37)); }
