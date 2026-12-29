package com.ejemplo.prueba;

/** La app que instala la prueba de `asteroid-apps/instalar`. */
public class Main extends android.app.Activity {
    @Override
    protected void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        android.widget.TextView text = new android.widget.TextView(this);
        text.setText("Hola desde la app de prueba");
        text.setTextSize(24);
        setContentView(text);
    }
}
