#include <stdio.h>
#include <stdlib.h>
#define T(x) do{ if(__builtin_expect(x,0)) abort(); }while(0)
int main(){ long count=0; for(long i=0;i<5000;i++) for(long j=0;j<5000;j++){ long s; T(__builtin_add_overflow(i,j,&s)); if(s%3==0) T(__builtin_add_overflow(count,1L,&count)); } printf("%ld\n",count); }
