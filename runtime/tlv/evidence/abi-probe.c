__thread int v;
__thread char big[100] = {1};
long f(long a, long b, long c, double d) { long s = a*b; v += c; return s + v + (long)d + big[3]; }
