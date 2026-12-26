package es.raul.asteroid.camara;

import java.io.File;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.util.ArrayList;

/**
 * Vídeo Motion JPEG en contenedor AVI: cada fotograma es un JPEG completo,
 * como los que ya da el motor de cámara. Sin sonido. Se reproduce en
 * cualquier reproductor corriente (VLC, mpv, ffplay).
 *
 * Se escribe a un archivo temporal y al cerrar se rellenan las cabeceras
 * con el número real de fotogramas y la velocidad media medida, para que
 * la duración sea la de verdad aunque el sensor no dé un ritmo fijo.
 */
final class AviMjpeg {
    private final RandomAccessFile out;
    private final int width;
    private final int height;
    private final ArrayList<long[]> index = new ArrayList<>(); // desplazamiento, tamaño
    private long moviStart;
    private long firstFrameAt;
    private long lastFrameAt;
    private int maxFrame;

    AviMjpeg(File file, int width, int height) throws IOException {
        this.width = width;
        this.height = height;
        out = new RandomAccessFile(file, "rw");
        out.setLength(0);
        writeHeader(15); // velocidad provisional; se corrige al cerrar
    }

    int frames() { return index.size(); }

    synchronized void frame(byte[] jpeg) throws IOException {
        long now = System.nanoTime();
        if (index.isEmpty()) firstFrameAt = now;
        lastFrameAt = now;
        long at = out.getFilePointer();
        fourcc("00dc");
        u32(jpeg.length);
        out.write(jpeg);
        if ((jpeg.length & 1) == 1) out.write(0);
        index.add(new long[] { at - moviStart, jpeg.length });
        if (jpeg.length > maxFrame) maxFrame = jpeg.length;
    }

    /** Cierra y deja el AVI válido. Devuelve los fotogramas guardados. */
    synchronized int close() throws IOException {
        int frames = index.size();
        long idxAt = out.getFilePointer();
        fourcc("idx1");
        u32(frames * 16L);
        for (long[] e : index) {
            fourcc("00dc");
            u32(0x10); // fotograma clave: todos lo son en MJPEG
            u32(e[0]);
            u32(e[1]);
        }
        long end = out.getFilePointer();
        double seconds = frames > 1 ? (lastFrameAt - firstFrameAt) / 1e9 : 0;
        double fps = seconds > 0 ? (frames - 1) / seconds : 15;
        if (fps < 1) fps = 1;
        if (fps > 60) fps = 60;
        // Cabeceras definitivas y tamaños de las listas.
        out.seek(0);
        writeHeader(fps);
        patch(4, end - 8);                    // tamaño RIFF
        patch(moviStart - 4, idxAt - moviStart); // tamaño de la lista movi
        out.close();
        return frames;
    }

    private void patch(long at, long value) throws IOException {
        out.seek(at);
        u32(value);
    }

    private void writeHeader(double fps) throws IOException {
        int frames = index.size();
        int scale = 1000;
        int rate = Math.max(1, (int) Math.round(fps * scale));
        fourcc("RIFF"); u32(0); fourcc("AVI ");
        fourcc("LIST"); u32(4 + 64 + 8 + 116); fourcc("hdrl");
        fourcc("avih"); u32(56);
        u32(Math.round(1_000_000.0 / fps)); // microsegundos por fotograma
        u32((long) (maxFrame * fps));       // bytes por segundo, aproximado
        u32(0);                             // relleno
        u32(0x10);                          // tiene índice
        u32(frames);
        u32(0);                             // fotogramas iniciales
        u32(1);                             // una pista
        u32(maxFrame);
        u32(width); u32(height);
        u32(0); u32(0); u32(0); u32(0);     // reservado
        fourcc("LIST"); u32(4 + 64 + 8 + 40); fourcc("strl");
        fourcc("strh"); u32(56);
        fourcc("vids"); fourcc("MJPG");
        u32(0);                             // banderas
        u32(0);                             // prioridad e idioma
        u32(0);                             // fotogramas iniciales
        u32(scale); u32(rate);
        u32(0);                             // inicio
        u32(frames);                        // duración en fotogramas
        u32(maxFrame);
        u32(0xFFFFFFFFL);                   // calidad: la del JPEG
        u32(0);                             // tamaño de muestra
        u16(0); u16(0); u16(width); u16(height);
        fourcc("strf"); u32(40);
        u32(40); u32(width); u32(height);
        u16(1); u16(24);
        fourcc("MJPG");
        u32((long) width * height * 3);
        u32(0); u32(0); u32(0); u32(0);
        fourcc("LIST"); u32(0); fourcc("movi");
        moviStart = out.getFilePointer() - 4;
    }

    private void fourcc(String s) throws IOException { out.writeBytes(s); }
    private void u16(int v) throws IOException {
        out.write(v & 0xFF); out.write((v >> 8) & 0xFF);
    }
    private void u32(long v) throws IOException {
        out.write((int) v & 0xFF);
        out.write((int) (v >> 8) & 0xFF);
        out.write((int) (v >> 16) & 0xFF);
        out.write((int) (v >> 24) & 0xFF);
    }
}
