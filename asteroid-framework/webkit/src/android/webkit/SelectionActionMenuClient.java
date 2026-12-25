package android.webkit;

import android.content.Context;
import android.content.pm.ResolveInfo;
import android.view.MenuItem;
import java.util.Collections;
import java.util.List;

/** Opciones que el fabricante añade al menú de texto seleccionado: ninguna. */
public class SelectionActionMenuClient {
    public SelectionActionMenuClient() {}
    public List<ResolveInfo> filterTextProcessingActivities(Context context, int type, List<ResolveInfo> list) { return list; }
    public List<MenuItem> getAdditionalMenuItems(Context context, int type, boolean editable, boolean password, String text) {
        return Collections.emptyList();
    }
    public int[] getDefaultMenuItemOrder(int type) { return new int[0]; }
    public boolean handleMenuItemClick(Context context, MenuItem item) { return false; }
}
