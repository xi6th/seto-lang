#include <stdio.h>
int main(){ long count=0; for(long i=0;i<5000;i++) for(long j=0;j<5000;j++) if((i+j)%3==0) count++; printf("%ld\n",count); }
