package android.hardware.camera2.params;

import android.graphics.Point;
import android.graphics.Rect;

public final class Face {
    public static final int ID_UNSUPPORTED = -1, SCORE_MIN = 1, SCORE_MAX = 100;
    private final Rect bounds;
    private final int score;
    Face(Rect bounds, int score) { this.bounds = bounds; this.score = score; }
    public Rect getBounds() { return bounds; }
    public int getScore() { return score; }
    public int getId() { return ID_UNSUPPORTED; }
    public Point getLeftEyePosition() { return null; }
    public Point getRightEyePosition() { return null; }
    public Point getMouthPosition() { return null; }
}
