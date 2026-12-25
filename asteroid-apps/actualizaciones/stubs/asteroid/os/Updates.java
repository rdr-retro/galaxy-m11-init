package asteroid.os;

/** La de verdad está en crates/vm/src/update.rs. */
public final class Updates {
    public static native String state();
    public static native boolean check();
    public static native boolean download();
    public static native boolean restart();
}
