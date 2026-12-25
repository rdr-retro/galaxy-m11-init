package android.webkit;

import android.content.Context;
import android.view.ActionMode;
import android.view.Menu;
import android.view.MenuItem;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

/** Barra de «buscar en la página». */
public class FindActionModeCallback implements ActionMode.Callback {
    private final EditText input;
    private final InputMethodManager keyboard;
    private WebView web;

    public FindActionModeCallback(Context context) {
        input = new EditText(context);
        input.setSingleLine(true);
        keyboard = context.getSystemService(InputMethodManager.class);
    }

    public void setText(String text) { input.setText(text); }
    public void setWebView(WebView view) { web = view; }
    public void findAll() { if (web != null) web.findAllAsync(input.getText().toString()); }
    public void showSoftInput() { if (input.requestFocus()) keyboard.showSoftInput(input, 0); }

    @Override public boolean onCreateActionMode(ActionMode mode, Menu menu) { mode.setCustomView(input); return true; }
    @Override public boolean onPrepareActionMode(ActionMode mode, Menu menu) { return false; }
    @Override public boolean onActionItemClicked(ActionMode mode, MenuItem item) { return false; }
    @Override public void onDestroyActionMode(ActionMode mode) {
        if (web != null) web.notifyFindDialogDismissed();
        keyboard.hideSoftInputFromWindow(input.getWindowToken(), 0);
    }
}
