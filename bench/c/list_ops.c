#include <stdio.h>
#include <stdlib.h>
int main(){ long n=5000000; long cap=4,len=0; long*xs=malloc(cap*8); for(long i=0;i<n;i++){ if(len==cap){cap*=2;xs=realloc(xs,cap*8);} xs[len++]=i*2;} long t=0; for(long i=0;i<n;i++) t+=xs[i]; printf("%ld\n",t); }
