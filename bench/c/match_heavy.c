#include <stdio.h>
typedef struct { int tag; long k; } Op;
__attribute__((noinline)) long apply(long acc, const Op*op){ switch(op->tag){case 0:return acc+op->k;case 1:return acc-op->k;default:return acc;} }
int main(){ Op ops[4]={{0,3},{1,1},{2,0},{0,2}}; long acc=0; for(long i=0;i<20000000;i++) acc=apply(acc,&ops[i%4]); printf("%ld\n",acc); }
