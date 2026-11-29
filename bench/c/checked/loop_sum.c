#include <stdio.h>
#include <stdlib.h>
#define T(x) do{ if(__builtin_expect(x,0)) abort(); }while(0)
int main(){ long total=0; for(long i=0;i<100000000;i++){ long a,b; T(__builtin_mul_overflow(i%7,3L,&a)); T(__builtin_add_overflow(a,1L,&b)); T(__builtin_add_overflow(total,b,&total)); } printf("%ld\n", total); }
