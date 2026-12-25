package android.hardware.camera2.params;

import android.graphics.Point;
import android.graphics.Rect;
import android.util.Size;

public final class MeteringRectangle {
    public static final int METERING_WEIGHT_DONT_CARE = 0, METERING_WEIGHT_MIN = 0, METERING_WEIGHT_MAX = 1000;
    private final int x, y, width, height, weight;
    public MeteringRectangle(int x, int y, int width, int height, int weight) {
        if (x < 0 || y < 0 || width < 0 || height < 0 || weight < METERING_WEIGHT_MIN || weight > METERING_WEIGHT_MAX) throw new IllegalArgumentException("invalid metering rectangle");
        this.x = x; this.y = y; this.width = width; this.height = height; this.weight = weight;
    }
    public MeteringRectangle(Point p, Size s, int weight) { this(p.x, p.y, s.getWidth(), s.getHeight(), weight); }
    public MeteringRectangle(Rect r, int weight) { this(r.left, r.top, r.width(), r.height(), weight); }
    public int getX() { return x; }
    public int getY() { return y; }
    public int getWidth() { return width; }
    public int getHeight() { return height; }
    public int getMeteringWeight() { return weight; }
    public Point getUpperLeftPoint() { return new Point(x, y); }
    public Size getSize() { return new Size(width, height); }
    public Rect getRect() { return new Rect(x, y, x + width, y + height); }
    @Override public boolean equals(Object o) { return o instanceof MeteringRectangle && equals((MeteringRectangle) o); }
    public boolean equals(MeteringRectangle o) { return o != null && x == o.x && y == o.y && width == o.width && height == o.height && weight == o.weight; }
    @Override public int hashCode() { return ((((x * 31) + y) * 31 + width) * 31 + height) * 31 + weight; }
    @Override public String toString() { return "(x:" + x + ", y:" + y + ", w:" + width + ", h:" + height + ", wt:" + weight + ")"; }
}
