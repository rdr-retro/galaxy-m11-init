package android.util;

import java.util.Objects;

public final class Range<T extends Comparable<? super T>> {
    private final T lower, upper;
    public Range(T lower, T upper) {
        this.lower = Objects.requireNonNull(lower, "lower must not be null");
        this.upper = Objects.requireNonNull(upper, "upper must not be null");
        if (lower.compareTo(upper) > 0) throw new IllegalArgumentException("lower must be less than or equal to upper");
    }
    public static <T extends Comparable<? super T>> Range<T> create(T lower, T upper) { return new Range<>(lower, upper); }
    public T getLower() { return lower; }
    public T getUpper() { return upper; }
    public boolean contains(T v) { return v.compareTo(lower) >= 0 && v.compareTo(upper) <= 0; }
    public boolean contains(Range<T> r) { return r.lower.compareTo(lower) >= 0 && r.upper.compareTo(upper) <= 0; }
    public T clamp(T v) { return v.compareTo(lower) < 0 ? lower : v.compareTo(upper) > 0 ? upper : v; }
    private static <T extends Comparable<? super T>> T min(T a, T b) { return a.compareTo(b) <= 0 ? a : b; }
    private static <T extends Comparable<? super T>> T max(T a, T b) { return a.compareTo(b) >= 0 ? a : b; }
    public Range<T> intersect(Range<T> r) { return new Range<>(max(lower, r.lower), min(upper, r.upper)); }
    public Range<T> intersect(T a, T b) { return intersect(new Range<>(a, b)); }
    public Range<T> extend(Range<T> r) { return new Range<>(min(lower, r.lower), max(upper, r.upper)); }
    public Range<T> extend(T a, T b) { return extend(new Range<>(a, b)); }
    public Range<T> extend(T v) { return extend(v, v); }
    @Override public boolean equals(Object o) { return o instanceof Range && lower.equals(((Range<?>) o).lower) && upper.equals(((Range<?>) o).upper); }
    @Override public int hashCode() { return 31 * lower.hashCode() + upper.hashCode(); }
    @Override public String toString() { return "[" + lower + ", " + upper + "]"; }
}
