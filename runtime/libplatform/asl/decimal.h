/* Original binary64 conversion for the freestanding formatter. Apache-2.0.
 * Scale the integer significand by 2^e or 5^-e (moving the decimal point
 * left by -e places). Even (2^53-1)*5^1074 fits in 768 decimal digits.
 * Work in base 10^9 and take up to 29 binary or 12 quinary steps per pass. */
static int exact_digits(char *digits, u64 mantissa, int e) {
  u32 limbs[86];
  int count = 0;
  do {
    limbs[count++] = mantissa % 1000000000;
    mantissa /= 1000000000;
  } while (mantissa);
  while (e) {
    u64 factor = 1;
    if (e > 0) {
      int shift = e > 29 ? 29 : e;
      factor <<= shift;
      e -= shift;
    } else {
      for (int i = 0; i < 12 && e; i++, e++) factor *= 5;
    }
    u64 carry = 0;
    for (int i = 0; i < count; i++) {
      u64 product = limbs[i] * factor + carry;
      limbs[i] = product % 1000000000;
      carry = product / 1000000000;
    }
    if (carry) limbs[count++] = (u32)carry;
  }
  int n = 0;
  while (count) {
    u32 v = limbs[--count];
    for (u32 place = 100000000; place; place /= 10) {
      if (n || v >= place || (!count && place == 1)) digits[n++] = '0' + v / place;
      v %= place;
    }
  }
  return n;
}

/* Keep significant digits, rounding once to nearest, ties to even.
 * A carry through the leading digit also changes %g's notation choice. */
static void rounded(char *d, int *n, int *exp, long keep) {
  if (keep >= *n) return;
  int up = 0;
  if (keep >= 0) {
    up = d[keep] > '5';
    if (d[keep] == '5') {
      up = keep && ((d[keep - 1] - '0') & 1);
      for (int i = (int)keep + 1; i < *n; i++) up |= d[i] != '0';
    }
  }
  *n = keep > 0 ? (int)keep : 0;
  if (up) {
    while (*n && d[*n - 1] == '9') --*n;
    if (*n) ++d[*n - 1];
    else {
      d[0] = '1';
      *n = 1;
      ++*exp;
    }
  } else if (!*n) {
    d[0] = '0';
    *n = 1;
    *exp = 0;
  }
}

static void decimal(struct sbuf *b, double value, char conv, long width, long prec,
                    int left, int zero, int plus, int space, int alt) {
  union { double f; u64 bits; } x = {value};
  char sign = x.bits >> 63 ? '-' : plus ? '+' : space ? ' ' : 0;
  int field = (x.bits >> 52) & 2047;
  u64 m = x.bits & ((1UL << 52) - 1);
  int upper = conv >= 'A' && conv <= 'Z';
  if (upper) conv += 'a' - 'A';
  if (field == 2047) {
    long padding = width - 3 - !!sign;
    if (!left) pad(b, ' ', padding);
    if (sign) put(b, sign);
    puts_n(b, m ? (upper ? "NAN" : "nan") : (upper ? "INF" : "inf"), 3);
    if (left) pad(b, ' ', padding);
    return;
  }
  if (field) m |= 1UL << 52;
  int e = !m ? 0 : field ? field - 1075 : -1074;
  char d[768];
  int n = exact_digits(d, m, e);
  int exp = n - 1 + (e < 0 ? e : 0);
  if (prec < 0) prec = 6;
  if (conv == 'g' && !prec) prec = 1;
  if (prec > 2147483647) prec = 2147483647;
  int before = exp;
  rounded(d, &n, &exp, conv == 'f' ? prec + exp + 1 : conv == 'e' ? prec + 1 : prec);

  int sci = conv == 'e' || (conv == 'g' && (exp < -4 || exp >= prec));
  int point = sci ? 1 : exp + 1;
  if (conv == 'g') {
    /* Linux printf retains only the decimal point when rounding switches
     * an all-integer alternate form to exponential notation. */
    if (alt && before + 1 == prec && exp == prec) prec = 1;
    if (!alt) {
      while (n > 1 && d[n - 1] == '0') --n;
      prec = n;
    }
    prec = prec > point ? prec - point : 0;
  }
  int power = exp < 0 ? -exp : exp;
  long padding = width - !!sign - (point > 0 ? point : 1) - (prec || alt)
                 - prec - (sci ? 4 + (power >= 100) : 0);
  if (!left && !zero) pad(b, ' ', padding);
  if (sign) put(b, sign);
  if (!left && zero) pad(b, '0', padding);
  if (point <= 0) put(b, '0');
  for (int i = 0; i < point; i++) put(b, i < n ? d[i] : '0');
  if (prec || alt) put(b, '.');
  for (long i = point; i < point + prec; i++) put(b, i >= 0 && i < n ? d[i] : '0');
  if (sci) {
    put(b, upper ? 'E' : 'e');
    put(b, exp < 0 ? '-' : '+');
    if (power >= 100) put(b, '0' + power / 100);
    put(b, '0' + power / 10 % 10);
    put(b, '0' + power % 10);
  }
  if (left) pad(b, ' ', padding);
}
