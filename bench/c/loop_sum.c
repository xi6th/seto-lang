#include <stdio.h>
int main(){ long total=0; for(long i=0;i<100000000;i++) total += i % 7 * 3 + 1; printf("%ld\n", total); }
