#include <stdio.h>
#include <stdlib.h>
typedef struct { int tag; long k; } Op;
__attribute__((noinline)) long apply(long acc, const Op*op){ long r; switch(op->tag){case 0: if(__builtin_add_overflow(acc,op->k,&r)) abort(); return r; case 1: if(__builtin_sub_overflow(acc,op->k,&r)) abort(); return r; default:return acc;} }
int main(){ Op ops[4]={{0,3},{1,1},{2,0},{0,2}}; long acc=0; for(long i=0;i<20000000;i++){ long j=i%4; if((unsigned long)j>=4) abort(); acc=apply(acc,&ops[j]); } printf("%ld\n",acc); }
