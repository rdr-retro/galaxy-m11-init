package android.webkit;

import android.os.Handler;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;

/**
 * Une el teclado del sistema con la vista que edita texto. El motor atiende
 * sus conexiones en un hilo propio: cada orden se entrega en el suyo.
 */
final class TextInput {
    private static View served;
    private static InputConnection connection;
    private static EditorInfo info;

    private TextInput() {}

    /** La vista {@code v} pasa a recibir el texto. */
    static void start(View v) {
        served = v;
        connection = null;
        if (v == null) return;
        Handler own = v.getHandler();
        if (own == null || own.getLooper().isCurrentThread()) open(v); else own.post(() -> open(v));
    }

    private static void open(View v) {
        EditorInfo e = new EditorInfo();
        e.packageName = v.getContext().getPackageName();
        e.fieldId = v.getId();
        InputConnection c = v.onCreateInputConnection(e);
        if (served != v) return;
        info = e;
        connection = c;
    }

    private static boolean run(Runnable r) {
        InputConnection c = connection;
        if (c == null) return false;
        Handler h = c.getHandler();
        if (h == null || h.getLooper().isCurrentThread()) r.run(); else h.post(r);
        return true;
    }

    static boolean active() { return connection != null; }

    static boolean commit(String text) {
        InputConnection c = connection;
        return run(() -> c.commitText(text, 1));
    }

    static boolean delete() {
        InputConnection c = connection;
        return run(() -> {
            CharSequence s = c.getSelectedText(0);
            if (s != null && s.length() > 0) c.commitText("", 1); else c.deleteSurroundingText(1, 0);
        });
    }

    static boolean enter() {
        InputConnection c = connection;
        EditorInfo e = info;
        return run(() -> {
            int action = e.imeOptions & EditorInfo.IME_MASK_ACTION;
            boolean lines = (e.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) != 0;
            if (!lines && action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED) {
                c.performEditorAction(action);
            } else {
                c.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER));
                c.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER));
            }
        });
    }
}
