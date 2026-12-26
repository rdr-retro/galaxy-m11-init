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
import android.hardware.camera2.CaptureResult;
import android.hardware.camera2.TotalCaptureResult;
import android.media.Image;
import android.media.ImageReader;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.Looper;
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
import java.io.File;
import java.io.FileInputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.Arrays;

/** Cámara de ASTEROID: imagen en directo, píldora para la foto y círculo rojo para grabar. */
public final class CameraActivity extends Activity {
    private TextureView preview;
    private TextView message;
    private CameraDevice device;
    private volatile CameraCaptureSession session;
    private volatile PhotoFocus focus;
    private int[] afModes;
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
    // Vídeo: fotogramas JPEG 1280x720 del motor, uno tras otro, en un
    // AVI Motion JPEG. Sin sonido; el motor no da flujo de vídeo ni hay
    // codificador H.264 en el sistema, pero esto se reproduce en todo.
    private int videoW = 1280, videoH = 720;
    private ImageReader videoReader;
    private HardwareVideo selected, encoder;
    private Surface encoderInput;
    private String selectedCamera;

    private void videoMode(boolean next) {
        if (recording) return;
        HardwareVideo[] options = null;
        try {
            CameraManager manager = (CameraManager)getSystemService(CAMERA_SERVICE);
            if (activeId != null) options = HardwareVideo.options(manager.getCameraCharacteristics(activeId));
        } catch (Exception | LinkageError unavailable) {
            android.util.Log.w("Camara","MediaCodec no disponible");
        }
        if (activeId == null || !activeId.equals(selectedCamera)) selected = null;
        selectedCamera = activeId;
        int count = options == null ? 0 : options.length;
        int index = count;
        for (int i=0; i<count; i++)
            if (selected != null && selected.width == options[i].width && selected.height == options[i].height) index=i;
        if (next) index=(index+1)%(count+1);
        selected = index<count ? options[index] : null;
        String format = selected == null ? "AVI · MJPEG" : "MP4 · H.264 hardware · "+selected.width+"×"+selected.height;
        modePanel.setText("Vídeo sin sonido\\n\\n"+format+"\\n\\n"+
                (count==0 ? "H.264 por hardware no disponible" : "Toca aquí para cambiar formato o tamaño")+
                "\\nModo para cerrar");
    }

    private AviMjpeg avi;
    private File aviFile;
    private boolean recording;
    private boolean wantFrame;
    private long recordStarted;
    private TextView recordClock;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private Runnable sessionReady;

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
        // Franjas de azul oscuro: arriba la barra con «Modo»/«Ajustes»
        // y abajo la de píldora, rojo y círculos. En horizontal, la
        // franja de controles es la de la derecha, también azul oscuro.
        View topBarView = new View(this);
        topBarView.setBackgroundColor(0xFF0A1F44);
        root.addView(topBarView, new FrameLayout.LayoutParams(-1, (int) (56 * dp)));
        View bottomBarView = new View(this);
        bottomBarView.setBackgroundColor(0xFF0A1F44);
        root.addView(bottomBarView, new FrameLayout.LayoutParams(-1, (int) (190 * dp),
                Gravity.BOTTOM));
        // La imagen en directo en su relación de aspecto, sin estirar:
        // el sensor da 1440x1080 girado, o sea 3:4 en vertical y 4:3 en
        // horizontal. Lo que sobra son las franjas de arriba y abajo;
        // en horizontal, la franja de controles va a la derecha.
        root.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, orr, ob) -> {
            int w = r - l, h = b - t;
            if (w <= 0 || h <= 0) return;
            boolean land = w > h;
            int topBar = (int) (56 * dp);
            int bottomBar = (int) (190 * dp);
            int rightBar = (int) (190 * dp);
            FrameLayout.LayoutParams tb = (FrameLayout.LayoutParams) topBarView.getLayoutParams();
            if (tb.width != w || tb.height != topBar) {
                tb.width = w; tb.height = topBar;
                tb.gravity = Gravity.TOP | Gravity.LEFT;
                topBarView.setLayoutParams(tb);
            }
            FrameLayout.LayoutParams bb = (FrameLayout.LayoutParams) bottomBarView.getLayoutParams();
            int bbW = land ? rightBar : w;
            int bbH = land ? h - topBar : bottomBar;
            int bbLeft = land ? w - rightBar : 0;
            int bbTop = land ? topBar : h - bottomBar;
            if (bb.width != bbW || bb.height != bbH || bb.leftMargin != bbLeft
                    || bb.topMargin != bbTop) {
                bb.width = bbW; bb.height = bbH;
                bb.leftMargin = bbLeft; bb.topMargin = bbTop;
                bb.gravity = Gravity.TOP | Gravity.LEFT;
                bottomBarView.setLayoutParams(bb);
            }
            int availW = land ? w - rightBar : w;
            int availH = h - topBar - (land ? 0 : bottomBar);
            float aspect = land ? 4f / 3f : 3f / 4f;
            int pw = availW, ph = Math.round(pw / aspect);
            if (ph > availH) { ph = availH; pw = Math.round(ph * aspect); }
            FrameLayout.LayoutParams lp = (FrameLayout.LayoutParams) preview.getLayoutParams();
            int left = (availW - pw) / 2;
            int top = topBar + (availH - ph) / 2;
            if (lp.width != pw || lp.height != ph || lp.leftMargin != left || lp.topMargin != top) {
                lp.width = pw; lp.height = ph;
                lp.leftMargin = left; lp.topMargin = top;
                lp.gravity = Gravity.TOP | Gravity.LEFT;
                preview.setLayoutParams(lp);
            }
        });

        message = new TextView(this);
        message.setTextColor(0xFFFFFFFF);
        message.setTextSize(17);
        message.setGravity(Gravity.CENTER);
        FrameLayout.LayoutParams mp = new FrameLayout.LayoutParams(-1, -2, Gravity.CENTER);
        root.addView(message, mp);

        // Botones píldora pequeños en la barra superior, a la derecha y
        // colocados horizontalmente: «Ajustes» blanco y «Modo» morado a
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
        // «Modo» a la derecha del todo, con 12 dp de margen derecho.
        mpill.rightMargin = (int) (12 * dp);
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
        // 12 dp de margen derecho para «Modo», 68 dp suyos y 12 dp de
        // hueco entre ambos: «Ajustes» queda justo a su izquierda.
        sp.rightMargin = (int) (92 * dp);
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

        modePanel = new TextView(this);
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
            if (recording) return;
            videoMode(false);
            boolean show = modePanel.getVisibility() != View.VISIBLE;
            settingsPanel.setVisibility(View.GONE);
            modePanel.setVisibility(show ? View.VISIBLE : View.GONE);
        });
        modePanel.setOnClickListener(v -> videoMode(true));

        recordClock = new TextView(this);
        recordClock.setTextColor(0xFFFFFFFF);
        recordClock.setTextSize(15);
        recordClock.setGravity(Gravity.CENTER);
        GradientDrawable clockBg = new GradientDrawable();
        clockBg.setColor(0xCCE53935);
        clockBg.setCornerRadius(999 * dp);
        recordClock.setBackground(clockBg);
        recordClock.setVisibility(View.GONE);
        FrameLayout.LayoutParams cp = new FrameLayout.LayoutParams(
                (int) (92 * dp), (int) (28 * dp), Gravity.TOP | Gravity.LEFT);
        cp.leftMargin = (int) (12 * dp);
        cp.topMargin = (int) (12 * dp);
        root.addView(recordClock, cp);

        controls = new Controls(this, new Controls.Press() {
            @Override public void photo() { takePhoto(); }
            @Override public void record() { toggleRecord(); }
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
        recordClock.bringToFront();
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
        if (recording) stopRecord();
        closeSession();
        if (device != null) { device.close(); device = null; }
        if (reader != null) { reader.close(); reader = null; }
        if (videoReader != null) { videoReader.close(); videoReader = null; }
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
            afModes = manager.getCameraCharacteristics(id)
                    .get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES);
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
                + "Vídeo sin sonido en DCIM/Camera · Formatos en Modo\n\n"
                + "Toca aquí para cerrar");
    }

    /** Tocar un círculo: cierra la cámara de ahora y abre la elegida. */
    private void switchTo(int index) {
        if (recording) {
            Toast.makeText(this, R.string.recording, Toast.LENGTH_SHORT).show();
            return;
        }
        if (index < 0 || index >= ids.length || ids[index].equals(activeId)) return;
        closeSession();
        if (device != null) { device.close(); device = null; }
        if (reader != null) { reader.close(); reader = null; }
        open(ids[index]);
    }

    private void closeSession() {
        CameraCaptureSession previous = session;
        session = null;
        focus = null;
        if (previous != null) previous.close();
    }

    private void start() { start(reader); }

    private void start(ImageReader target) {
        try {
            final Surface input = encoderInput;
            final boolean video = input != null || target == videoReader;
            final CameraDevice camera = device;
            SurfaceTexture texture = preview.getSurfaceTexture();
            if (input != null) texture.setDefaultBufferSize(encoder.width, encoder.height);
            else texture.setDefaultBufferSize(1440, 1080);
            Surface surface = new Surface(texture);
            device.createCaptureSession(Arrays.asList(surface, input != null ? input : target.getSurface()),
                    new CameraCaptureSession.StateCallback() {
                        @Override public void onConfigured(CameraCaptureSession s) {
                            if (device != camera || input != encoderInput || target != (video ? videoReader : reader)) {
                                s.close();
                                return;
                            }
                            try {
                                CaptureRequest.Builder b =
                                        camera.createCaptureRequest(video ? CameraDevice.TEMPLATE_RECORD
                                                : CameraDevice.TEMPLATE_PREVIEW);
                                int mode = focusMode(afModes, video);
                                if (mode >= 0) b.set(CaptureRequest.CONTROL_AF_MODE, mode);
                                b.addTarget(surface);
                                if (input != null) b.addTarget(input);
                                s.setRepeatingRequest(b.build(), null, handler);
                                focus = video ? null : new PhotoFocus(s, b, mode, target.getSurface());
                                session = s;
                                Runnable ready = sessionReady;
                                sessionReady = null;
                                if (ready != null) handler.post(ready);
                            } catch (CameraAccessException | RuntimeException e) { sessionFailure(input); }
                        }
                        @Override public void onConfigureFailed(CameraCaptureSession s) { sessionFailure(input); }
                    }, handler);
        } catch (CameraAccessException | RuntimeException e) { sessionFailure(encoderInput); }
    }

    private void sessionFailure(Surface input) {
        if (input == null) { failed(); return; }
        ui.post(() -> { if (encoderInput == input) stopRecord(); });
    }

    private void takePhoto() {
        if (recording) {
            Toast.makeText(this, R.string.recording, Toast.LENGTH_SHORT).show();
            return;
        }
        if (device == null || session == null) {
            Toast.makeText(this, R.string.no_camera, Toast.LENGTH_SHORT).show();
            return;
        }
        PhotoFocus current = focus;
        if (current != null) handler.post(current::shoot);
    }

    static int focusMode(int[] modes, boolean video) {
        if (modes == null) return -1;
        int picture = CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE;
        int movie = CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO;
        for (int preferred : new int[]{video ? movie : picture, video ? picture : movie,
                CaptureRequest.CONTROL_AF_MODE_AUTO}) {
            for (int mode : modes) if (preferred == mode) return mode;
        }
        return -1;
    }

    /** Una operación por sesión, siempre en el hilo de cámara. */
    private final class PhotoFocus extends CameraCaptureSession.CaptureCallback {
        final CameraCaptureSession owner;
        final CaptureRequest.Builder previewRequest;
        final Handler worker = handler;
        final int mode;
        final Surface output;
        final Runnable timeout = this::capture;
        boolean busy, waiting;
        CaptureRequest still;

        PhotoFocus(CameraCaptureSession owner, CaptureRequest.Builder previewRequest, int mode, Surface output) {
            this.output = output;
            this.owner = owner;
            this.previewRequest = previewRequest;
            this.mode = mode;
        }

        void trigger(int action) throws CameraAccessException {
            previewRequest.set(CaptureRequest.CONTROL_AF_TRIGGER, action);
            try {
                owner.capture(previewRequest.build(), null, worker);
            } finally {
                previewRequest.set(CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AF_TRIGGER_IDLE);
            }
        }

        void shoot() {
            if (owner != session || busy || recording) return;
            busy = waiting = true;
            if (mode < 0) { capture(); return; }
            try {
                trigger(CaptureRequest.CONTROL_AF_TRIGGER_START);
                owner.setRepeatingRequest(previewRequest.build(), this, worker);
                worker.postDelayed(timeout, 1500);
            } catch (CameraAccessException | IllegalStateException | IllegalArgumentException e) {
                capture();
            }
        }

        @Override public void onCaptureCompleted(CameraCaptureSession s, CaptureRequest request,
                TotalCaptureResult result) {
            if (owner != session) return;
            if (request == still) { reset(); return; }
            if (!waiting) return;
            Integer state = result.get(CaptureResult.CONTROL_AF_STATE);
            if (state != null && (state == CaptureResult.CONTROL_AF_STATE_FOCUSED_LOCKED
                    || state == CaptureResult.CONTROL_AF_STATE_NOT_FOCUSED_LOCKED)) capture();
        }

        void capture() {
            if (!waiting) return;
            waiting = false;
            worker.removeCallbacks(timeout);
            if (owner != session || recording) return;
            try {
                CaptureRequest.Builder b = owner.getDevice()
                        .createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE);
                if (mode >= 0) b.set(CaptureRequest.CONTROL_AF_MODE, mode);
                b.addTarget(output);
                still = b.build();
                owner.capture(still, this, worker);
            } catch (CameraAccessException | IllegalStateException | IllegalArgumentException e) {
                reset();
                if (owner == session) failed();
            }
        }

        @Override public void onCaptureFailed(CameraCaptureSession s, CaptureRequest request,
                android.hardware.camera2.CaptureFailure failure) {
            if (owner == session && request == still) { reset(); failed(); }
        }

        void reset() {
            busy = false;
            still = null;
            if (mode < 0 || owner != session) return;
            try {
                trigger(CaptureRequest.CONTROL_AF_TRIGGER_CANCEL);
                owner.setRepeatingRequest(previewRequest.build(), null, worker);
            } catch (CameraAccessException | IllegalStateException | IllegalArgumentException e) {
                if (owner == session) failed();
            }
        }
    }

    /** 1280x720 si el sensor lo da; si no, el JPEG más parecido sin pasar de ahí. */
    private void chooseVideoSize() {
        videoW = 1280; videoH = 720;
        try {
            CameraManager m = (CameraManager) getSystemService(CAMERA_SERVICE);
            if (m == null || activeId == null) return;
            android.hardware.camera2.params.StreamConfigurationMap map = m
                    .getCameraCharacteristics(activeId)
                    .get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
            if (map == null) return;
            android.util.Size best = null;
            for (android.util.Size z : map.getOutputSizes(ImageFormat.JPEG)) {
                if (z.getWidth() > 1280 || z.getHeight() > 720) continue;
                if (best == null || z.getWidth() * z.getHeight()
                        > best.getWidth() * best.getHeight()) best = z;
            }
            if (best != null) { videoW = best.getWidth(); videoH = best.getHeight(); }
        } catch (Exception ignored) { }
    }

    /** Círculo rojo: empieza o para la grabación de vídeo. */
    private void toggleRecord() {
        if (recording) { stopRecord(); return; }
        if (device == null || session == null) {
            Toast.makeText(this, R.string.no_camera, Toast.LENGTH_SHORT).show();
            return;
        }
        try {
            if (activeId == null || !activeId.equals(selectedCamera)) selected = null;
            aviFile = new File(getCacheDir(), "video-" + System.currentTimeMillis() +
                    (selected == null ? ".avi" : ".mp4"));
            if (selected != null) {
                HardwareVideo current = selected.copy();
                int degrees = getWindowManager().getDefaultDisplay().getRotation()*90;
                encoderInput = current.start(aviFile, (current.rotation-degrees+360)%360,
                        () -> ui.post(() -> { if (encoder == current) stopRecord(); }));
                encoder = current;
            } else {
                chooseVideoSize();
                avi = new AviMjpeg(aviFile, videoW, videoH);
            }
        } catch (Exception | LinkageError e) {
            if (aviFile != null) aviFile.delete();
            failed(); return;
        }
        modePanel.setVisibility(View.GONE);
        recording = true;
        recordStarted = System.currentTimeMillis();
        controls.setRecording(true);
        recordClock.setText("● 00:00");
        recordClock.setVisibility(View.VISIBLE);
        ui.postDelayed(clockTick, 500);
        // Sesión nueva con el lector de vídeo: el motor pasa a dar
        // fotogramas JPEG de 1280x720 en vez de la foto grande.
        closeSession();
        if (encoderInput != null) { start(null); return; }
        videoReader = ImageReader.newInstance(videoW, videoH, ImageFormat.JPEG, 4);
        videoReader.setOnImageAvailableListener(r -> videoFrame(r.acquireNextImage()), handler);
        sessionReady = this::requestFrame;
        start(videoReader);
    }

    private final Runnable clockTick = new Runnable() {
        @Override public void run() {
            if (!recording) return;
            long s = (System.currentTimeMillis() - recordStarted) / 1000;
            recordClock.setText(String.format("● %02d:%02d", s / 60, s % 60));
            ui.postDelayed(this, 500);
        }
    };

    /** Pide el siguiente fotograma; uno cada vez, sin saturar el motor. */
    private void requestFrame() {
        if (!recording || device == null || session == null || videoReader == null) return;
        if (wantFrame) return;
        wantFrame = true;
        try {
            CaptureRequest.Builder b =
                    device.createCaptureRequest(CameraDevice.TEMPLATE_VIDEO_SNAPSHOT);
            int mode = focusMode(afModes, true);
            if (mode >= 0) b.set(CaptureRequest.CONTROL_AF_MODE, mode);
            b.addTarget(videoReader.getSurface());
            // Que el JPEG salga ya girado como se ve, no de lado.
            Integer turn = null;
            try {
                CameraManager m = (CameraManager) getSystemService(CAMERA_SERVICE);
                if (m != null && activeId != null) {
                    turn = m.getCameraCharacteristics(activeId)
                            .get(CameraCharacteristics.SENSOR_ORIENTATION);
                }
            } catch (Exception ignored) { }
            boolean land = preview.getWidth() > preview.getHeight();
            if (turn != null) b.set(CaptureRequest.JPEG_ORIENTATION, land ? 0 : turn);
            session.capture(b.build(), new CameraCaptureSession.CaptureCallback() {
                @Override public void onCaptureFailed(CameraCaptureSession s,
                        CaptureRequest request,
                        android.hardware.camera2.CaptureFailure failure) {
                    wantFrame = false;
                    if (recording && handler != null) handler.postDelayed(
                            CameraActivity.this::requestFrame, 200);
                }
            }, handler);
        } catch (Exception e) {
            wantFrame = false;
            if (recording && handler != null) handler.postDelayed(this::requestFrame, 200);
        }
    }

    private void videoFrame(Image image) {
        if (image == null) return;
        try {
            ByteBuffer buffer = image.getPlanes()[0].getBuffer();
            byte[] jpeg = new byte[buffer.remaining()];
            buffer.get(jpeg);
            if (recording && avi != null) avi.frame(jpeg);
        } catch (Exception e) {
            // Un fotograma perdido no mata la grabación.
        } finally {
            image.close();
            wantFrame = false;
            if (recording && handler != null) {
                // Tope de unas 15 imágenes por segundo: el JPEG del
                // motor manda, y el teléfono no tiene que cocerse.
                handler.postDelayed(this::requestFrame, 40);
            }
        }
    }

    /** Para, cierra el vídeo y lo guarda en DCIM/Camera. */
    private void stopRecord() {
        if (!recording) return;
        recording = false;
        wantFrame = false;
        controls.setRecording(false);
        recordClock.setVisibility(View.GONE);
        HardwareVideo mp4 = encoder;
        encoder = null;
        encoderInput = null;
        sessionReady = null;
        AviMjpeg done = avi;
        File file = aviFile;
        avi = null;
        aviFile = null;
        // De vuelta a la sesión de foto grande.
        closeSession();
        if (videoReader != null) { videoReader.close(); videoReader = null; }
        if (device != null) start(reader);
        new Thread(() -> {
            try {
                int frames = mp4 != null ? mp4.finish() : done == null ? 0 : done.close();
                if (frames < 2 || file == null) {
                    if (file != null) file.delete();
                    runOnUiThread(() -> Toast.makeText(this, R.string.failed,
                            Toast.LENGTH_SHORT).show());
                    return;
                }
                ContentValues values = new ContentValues();
                values.put(MediaStore.Video.Media.DISPLAY_NAME,
                        "ASTEROID_" + System.currentTimeMillis() + (mp4 != null ? ".mp4" : ".avi"));
                values.put(MediaStore.Video.Media.MIME_TYPE, mp4 != null ? "video/mp4" : "video/x-msvideo");
                values.put(MediaStore.Video.Media.RELATIVE_PATH, "DCIM/Camera");
                Uri uri = getContentResolver().insert(
                        MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values);
                if (uri == null) { failed(); return; }
                try (FileInputStream in = new FileInputStream(file);
                     OutputStream out = getContentResolver().openOutputStream(uri)) {
                    if (out == null) { failed(); return; }
                    byte[] buf = new byte[65536];
                    int n;
                    while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
                }
                file.delete();
                runOnUiThread(() -> Toast.makeText(this, R.string.video_saved,
                        Toast.LENGTH_SHORT).show());
            } catch (Exception e) { failed(); }
        }).start();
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
