package es.raul.asteroid.camara;

import android.app.Activity;
import android.content.ContentValues;
import android.graphics.ImageFormat;
import android.graphics.drawable.GradientDrawable;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.media.Image;
import android.media.ImageReader;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.provider.MediaStore;
import android.view.Gravity;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.TextView;
import android.widget.Toast;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.Arrays;

/** Cámara de ASTEROID: imagen en directo, píldora para la foto y círculo rojo para grabar. */
public final class CameraActivity extends Activity {
    private TextureView preview;
    private TextView message;
    private CameraDevice device;
    private CameraCaptureSession session;
    private ImageReader reader;
    private HandlerThread thread;
    private Handler handler;
    private Controls controls;
    private String[] ids = new String[0];
    private String[] labels = new String[0];
    private TextView settingsPanel;
    private TextView modePanel;
    private TextView modeButton;
    private TextView settingsButton;
    private String activeId;
    private float dp;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Pantalla completa: la barra de estado del sistema (batería,
        // wifi y hora) se oculta solo mientras la cámara está delante;
        // al salir, el sistema la devuelve como estaba.
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
        dp = getResources().getDisplayMetrics().density;
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xFF000000);
        preview = new TextureView(this);
        root.addView(preview, new FrameLayout.LayoutParams(-1, -1));

        message = new TextView(this);
        message.setTextColor(0xFFFFFFFF);
        message.setTextSize(17);
        message.setGravity(Gravity.CENTER);
        FrameLayout.LayoutParams mp = new FrameLayout.LayoutParams(-1, -2, Gravity.CENTER);
        root.addView(message, mp);

        // Botones píldora pequeños en la barra superior, a la derecha y
        // colocados horizontalmente: «Modo» morado y «Ajustes» blanco a
        // su derecha, iguales de tamaño y separados por 12 dp. En
        // horizontal quedan arriba a la derecha, por encima de los
        // controles girados de ese lado y sin superponerse con ellos.
        modeButton = new TextView(this);
        modeButton.setText(R.string.mode);
        modeButton.setTextColor(0xFFFFFFFF);
        modeButton.setTextSize(12);
        modeButton.setGravity(Gravity.CENTER);
        modeButton.setPadding((int) (14 * dp), (int) (6 * dp), (int) (14 * dp), (int) (6 * dp));
        GradientDrawable modeBg = new GradientDrawable();
        modeBg.setColor(0xFF7B1FA2);
        modeBg.setCornerRadius(999 * dp);
        modeButton.setBackground(modeBg);
        FrameLayout.LayoutParams mpill = new FrameLayout.LayoutParams(
                (int) (68 * dp), (int) (28 * dp), Gravity.TOP | Gravity.RIGHT);
        // 12 dp de margen derecho para «Ajustes», 68 dp suyos y 12 dp de
        // hueco entre ambos: «Modo» queda justo a su izquierda.
        mpill.rightMargin = (int) (92 * dp);
        mpill.topMargin = (int) (12 * dp);
        root.addView(modeButton, mpill);

        settingsButton = new TextView(this);
        settingsButton.setText(R.string.settings);
        settingsButton.setTextColor(0xFF000000);
        settingsButton.setTextSize(12);
        settingsButton.setGravity(Gravity.CENTER);
        settingsButton.setPadding((int) (14 * dp), (int) (6 * dp), (int) (14 * dp), (int) (6 * dp));
        GradientDrawable pillBg = new GradientDrawable();
        pillBg.setColor(0xFFFFFFFF);
        pillBg.setCornerRadius(999 * dp);
        settingsButton.setBackground(pillBg);
        FrameLayout.LayoutParams sp = new FrameLayout.LayoutParams(
                (int) (68 * dp), (int) (28 * dp), Gravity.TOP | Gravity.RIGHT);
        sp.rightMargin = (int) (12 * dp);
        sp.topMargin = (int) (12 * dp);
        root.addView(settingsButton, sp);

        // Paneles honestos: solo datos y modos reales, sin opciones que no
        // hagan nada. Van debajo de los dos botones y se excluyen entre sí.
        settingsPanel = new TextView(this);
        settingsPanel.setTextColor(0xFFFFFFFF);
        settingsPanel.setTextSize(16);
        settingsPanel.setPadding((int) (20 * dp), (int) (16 * dp), (int) (20 * dp), (int) (16 * dp));
        GradientDrawable panelBg = new GradientDrawable();
        panelBg.setColor(0xE61A1A1A);
        panelBg.setCornerRadius(24 * dp);
        settingsPanel.setBackground(panelBg);
        settingsPanel.setVisibility(View.GONE);
        FrameLayout.LayoutParams pp = new FrameLayout.LayoutParams(-1, -2, Gravity.TOP);
        pp.leftMargin = (int) (16 * dp);
        pp.rightMargin = (int) (16 * dp);
        pp.topMargin = (int) (56 * dp);
        root.addView(settingsPanel, pp);
        settingsButton.setOnClickListener(v -> {
            boolean show = settingsPanel.getVisibility() != View.VISIBLE;
            if (show) refreshSettings();
            modePanel.setVisibility(View.GONE);
            settingsPanel.setVisibility(show ? View.VISIBLE : View.GONE);
        });
        settingsPanel.setOnClickListener(v -> settingsPanel.setVisibility(View.GONE));

        // Panel honesto de modos: Foto funciona; el vídeo todavía no.
        modePanel = new TextView(this);
        modePanel.setText("Modo\n\n● Foto\n○ Vídeo: todavía no funciona\n\nToca aquí para cerrar");
        modePanel.setTextColor(0xFFFFFFFF);
        modePanel.setTextSize(16);
        modePanel.setPadding((int) (20 * dp), (int) (16 * dp), (int) (20 * dp), (int) (16 * dp));
        GradientDrawable modePanelBg = new GradientDrawable();
        modePanelBg.setColor(0xE61A1A1A);
        modePanelBg.setCornerRadius(24 * dp);
        modePanel.setBackground(modePanelBg);
        modePanel.setVisibility(View.GONE);
        FrameLayout.LayoutParams mpp = new FrameLayout.LayoutParams(-1, -2, Gravity.TOP);
        mpp.leftMargin = (int) (16 * dp);
        mpp.rightMargin = (int) (16 * dp);
        mpp.topMargin = (int) (56 * dp);
        root.addView(modePanel, mpp);
        modeButton.setOnClickListener(v -> {
            boolean show = modePanel.getVisibility() != View.VISIBLE;
            settingsPanel.setVisibility(View.GONE);
            modePanel.setVisibility(show ? View.VISIBLE : View.GONE);
        });
        modePanel.setOnClickListener(v -> modePanel.setVisibility(View.GONE));

        controls = new Controls(this, new Controls.Press() {
            @Override public void photo() { takePhoto(); }
            @Override public void record() {
                // El vídeo aún no está en el sistema: se dice, no se finge.
                Toast.makeText(CameraActivity.this, R.string.no_video, Toast.LENGTH_SHORT).show();
            }
            @Override public void camera(int index) { switchTo(index); }
        });
        // Controles a pantalla completa: en vertical van abajo y en
        // horizontal giran 90 grados a la derecha. «Modo» y «Ajustes»
        // quedan arriba a la derecha, sin pisarlos. El toque fuera de
        // los controles no se consume.
        root.addView(controls, new FrameLayout.LayoutParams(-1, -1));
        // Botones y paneles por encima de los controles para poder tocarlos.
        modeButton.bringToFront();
        settingsButton.bringToFront();
        settingsPanel.bringToFront();
        modePanel.bringToFront();
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });
        setContentView(root);
    }

    @Override
    protected void onResume() {
        super.onResume();
        thread = new HandlerThread("camara");
        thread.start();
        handler = new Handler(thread.getLooper());
        if (preview.isAvailable()) open(activeId);
        else preview.setSurfaceTextureListener(new TextureView.SurfaceTextureListener() {
            @Override public void onSurfaceTextureAvailable(SurfaceTexture s, int w, int h) { open(activeId); }
            @Override public void onSurfaceTextureSizeChanged(SurfaceTexture s, int w, int h) { }
            @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture s) { return true; }
            @Override public void onSurfaceTextureUpdated(SurfaceTexture s) { }
        });
    }

    @Override
    protected void onPause() {
        if (session != null) { session.close(); session = null; }
        if (device != null) { device.close(); device = null; }
        if (reader != null) { reader.close(); reader = null; }
        if (thread != null) { thread.quitSafely(); thread = null; }
        super.onPause();
    }

    /** Detecta las cámaras del sistema y abre la pedida (o la trasera). */
    private void open(String wanted) {
        try {
            CameraManager manager = (CameraManager) getSystemService(CAMERA_SERVICE);
            ids = manager == null ? new String[0] : manager.getCameraIdList();
            if (ids.length == 0) {
                activeId = null;
                runOnUiThread(() -> {
                    labels = new String[0];
                controls.setCameras(new String[0], -1);
                    message.setText(R.string.no_camera);
                });
                return;
            }
            String id = null;
            for (String each : ids) if (each.equals(wanted)) id = each;
            if (id == null) {
                id = ids[0];
                for (String each : ids) {
                    Integer facing = manager.getCameraCharacteristics(each)
                            .get(CameraCharacteristics.LENS_FACING);
                    if (facing != null && facing == CameraCharacteristics.LENS_FACING_BACK) { id = each; break; }
                }
            }
            activeId = id;
            final String chosen = id;
            // Un círculo por cámara detectada: F la frontal, número las demás.
            labels = new String[ids.length];
            int active = -1, back = 0;
            for (int i = 0; i < ids.length; i++) {
                Integer facing = manager.getCameraCharacteristics(ids[i])
                        .get(CameraCharacteristics.LENS_FACING);
                boolean front = facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT;
                labels[i] = front ? "F" : String.valueOf(++back);
                if (ids[i].equals(id)) active = i;
            }
            int shown = active;
            runOnUiThread(() -> {
                controls.setCameras(labels, shown);
                message.setText("");
            });
            reader = ImageReader.newInstance(4208, 3120, ImageFormat.JPEG, 2);
            reader.setOnImageAvailableListener(r -> save(r.acquireNextImage()), handler);
            manager.openCamera(chosen, new CameraDevice.StateCallback() {
                @Override public void onOpened(CameraDevice camera) {
                    if (!chosen.equals(activeId)) { camera.close(); return; }
                    device = camera; start();
                }
                @Override public void onDisconnected(CameraDevice camera) { camera.close(); }
                @Override public void onError(CameraDevice camera, int error) { camera.close(); }
            }, handler);
        } catch (Exception e) {
            runOnUiThread(() -> message.setText(R.string.no_camera));
        }
    }

    /** Ajustes reales de ahora: cámara activa y tamaños que usa la app. */
    private void refreshSettings() {
        String active = "ninguna";
        for (int i = 0; i < ids.length; i++) {
            if (ids[i].equals(activeId)) active = labels[i] + " (id " + ids[i] + ")";
        }
        settingsPanel.setText("Ajustes de cámara\n\n"
                + "Cámaras detectadas: " + ids.length + "\n"
                + "Cámara activa: " + active + "\n"
                + "Foto: 4208 × 3120, se guarda en DCIM/Camera\n"
                + "Vista previa: 1440 × 1080\n"
                + "Vídeo: todavía no funciona\n\n"
                + "Toca aquí para cerrar");
    }

    /** Tocar un círculo: cierra la cámara de ahora y abre la elegida. */
    private void switchTo(int index) {
        if (index < 0 || index >= ids.length || ids[index].equals(activeId)) return;
        if (session != null) { session.close(); session = null; }
        if (device != null) { device.close(); device = null; }
        if (reader != null) { reader.close(); reader = null; }
        open(ids[index]);
    }

    private void start() {
        try {
            SurfaceTexture texture = preview.getSurfaceTexture();
            texture.setDefaultBufferSize(1440, 1080);
            Surface surface = new Surface(texture);
            device.createCaptureSession(Arrays.asList(surface, reader.getSurface()),
                    new CameraCaptureSession.StateCallback() {
                        @Override public void onConfigured(CameraCaptureSession s) {
                            session = s;
                            try {
                                CaptureRequest.Builder b =
                                        device.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
                                b.addTarget(surface);
                                s.setRepeatingRequest(b.build(), null, handler);
                            } catch (CameraAccessException e) { failed(); }
                        }
                        @Override public void onConfigureFailed(CameraCaptureSession s) { failed(); }
                    }, handler);
        } catch (CameraAccessException e) { failed(); }
    }

    private void takePhoto() {
        if (device == null || session == null) {
            Toast.makeText(this, R.string.no_camera, Toast.LENGTH_SHORT).show();
            return;
        }
        try {
            CaptureRequest.Builder b =
                    device.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE);
            b.addTarget(reader.getSurface());
            session.capture(b.build(), null, handler);
        } catch (CameraAccessException e) { failed(); }
    }

    private void save(Image image) {
        if (image == null) return;
        try {
            ByteBuffer buffer = image.getPlanes()[0].getBuffer();
            byte[] jpeg = new byte[buffer.remaining()];
            buffer.get(jpeg);
            ContentValues values = new ContentValues();
            values.put(MediaStore.Images.Media.DISPLAY_NAME, "ASTEROID_" + System.currentTimeMillis() + ".jpg");
            values.put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg");
            values.put(MediaStore.Images.Media.RELATIVE_PATH, "DCIM/Camera");
            Uri uri = getContentResolver().insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values);
            if (uri == null) { failed(); return; }
            try (OutputStream out = getContentResolver().openOutputStream(uri)) {
                if (out == null) { failed(); return; }
                out.write(jpeg);
            }
            runOnUiThread(() -> Toast.makeText(this, R.string.saved, Toast.LENGTH_SHORT).show());
        } catch (Exception e) { failed(); }
        finally { image.close(); }
    }

    private void failed() {
        runOnUiThread(() -> Toast.makeText(this, R.string.failed, Toast.LENGTH_SHORT).show());
    }
}
