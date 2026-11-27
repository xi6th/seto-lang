#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(){ char*s=malloc(1); s[0]=0; long len=0; for(int i=0;i<40000;i++){ char*n=malloc(len+3); memcpy(n,s,len); memcpy(n+len,"ab",3); free(s); s=n; len+=2;} printf("%ld\n",len); }
