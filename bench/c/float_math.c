#include <stdio.h>
int main(){ double s=0; for(long i=1;i<50000000;i++){ double x=(double)i; s+=1.0/(x*x);} printf("%.15g\n", s); }
