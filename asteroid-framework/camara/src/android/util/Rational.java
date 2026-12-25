package android.util;

public final class Rational extends Number implements Comparable<Rational> {
    public static final Rational NaN = new Rational(0, 0), POSITIVE_INFINITY = new Rational(1, 0), NEGATIVE_INFINITY = new Rational(-1, 0), ZERO = new Rational(0, 1);
    private final int num, den;
    public Rational(int n, int d) {
        if (d < 0) { n = -n; d = -d; }
        int g = gcd(Math.abs(n), d);
        num = g > 1 ? n / g : n; den = g > 1 ? d / g : d;
    }
    private static int gcd(int a, int b) { while (b != 0) { int t = a % b; a = b; b = t; } return a; }
    public int getNumerator() { return num; }
    public int getDenominator() { return den; }
    public boolean isNaN() { return den == 0 && num == 0; }
    public boolean isInfinite() { return num != 0 && den == 0; }
    public boolean isFinite() { return den != 0; }
    public boolean isZero() { return isFinite() && num == 0; }
    @Override public double doubleValue() { return (double) num / den; }
    @Override public float floatValue() { return (float) num / den; }
    @Override public int intValue() { return den == 0 ? (int) floatValue() : num / den; }
    @Override public long longValue() { return den == 0 ? (long) floatValue() : num / den; }
    @Override public short shortValue() { return (short) intValue(); }
    public int compareTo(Rational o) { return isFinite() && o.isFinite() ? Long.compare((long) num * o.den, (long) o.num * den) : Double.compare(doubleValue(), o.doubleValue()); }
    public static Rational parseRational(String s) {
        int i = s.indexOf('/'); if (i < 0) i = s.indexOf(':');
        if (i < 0) throw new NumberFormatException("Invalid Rational: \"" + s + "\"");
        return new Rational(Integer.parseInt(s.substring(0, i)), Integer.parseInt(s.substring(i + 1)));
    }
    @Override public boolean equals(Object o) { return o instanceof Rational && num == ((Rational) o).num && den == ((Rational) o).den; }
    @Override public int hashCode() { return num << 16 ^ num >>> 16 ^ den; }
    @Override public String toString() { return isNaN() ? "NaN" : isInfinite() ? (num > 0 ? "Infinity" : "-Infinity") : num + "/" + den; }
}
