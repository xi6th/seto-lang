#include <stdio.h>
#include <stdlib.h>
#define T(x) do{ if(__builtin_expect(x,0)) abort(); }while(0)
int main(){ long n=5000000; long cap=4,len=0; long*xs=malloc(cap*8); for(long i=0;i<n;i++){ long v; T(__builtin_mul_overflow(i,2L,&v)); if(len==cap){cap*=2;xs=realloc(xs,cap*8);} xs[len++]=v;} long t=0; for(long i=0;i<n;i++){ T((unsigned long)i>=(unsigned long)len); T(__builtin_add_overflow(t,xs[i],&t)); } printf("%ld\n", t); }
