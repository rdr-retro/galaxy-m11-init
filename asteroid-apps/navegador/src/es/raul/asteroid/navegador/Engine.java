package es.raul.asteroid.navegador;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

// The host provides byte transport only. Rust parses and evaluates each document.
// Transport presents the same Chrome mobile UA the desktop/Asteroid captures
// used: with an unknown UA Google serves the classic homepage and YouTube
// may serve the anti-bot variant, which is a different page, not a paint bug.
final class Engine {
    static { System.loadLibrary("toby"); }
    private static native String render(String url, int width, int height);

    static final String UA =
        "Mozilla/5.0 (Linux; Android 14; SM-M115F) AppleWebKit/537.36 "
        + "(KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36";

    // Session cookies, kept across loads like a real browser tab.
    private static final Map<String, LinkedHashMap<String, String>> COOKIES =
        new LinkedHashMap<>();

    private int remaining = 64 * 1024 * 1024;
    private int requests = 256;
    private final long deadline = System.nanoTime() + 90_000_000_000L;
    private static final ThreadLocal<Engine> active = new ThreadLocal<>();

    static String load(String url, int width, int height) {
        active.set(new Engine());
        try {
            return render(url, width, height);
        } finally {
            active.remove();
        }
    }

    // Called from Rust: returns status line, header lines, blank line, body.
    private static byte[] fetch(String method, String url, String headers,
                                byte[] body, boolean follow) {
        try {
            Engine engine = active.get();
            if (engine == null) {
                engine = new Engine();
                active.set(engine);
            }
            return engine.download(method, new URL(url), headers, body, follow);
        } catch (IOException | RuntimeException e) {
            String message = e.getClass().getSimpleName() + ": " + String.valueOf(e.getMessage()).replace('\n', ' ').replace('\r', ' ');
            return ("0\nX-Error: " + message + "\n\n").getBytes(StandardCharsets.UTF_8);
        }
    }

    // Image bytes for the painter, same UA/cookies as the page.
    static byte[] fetchImage(String url) {
        try {
            Engine engine = new Engine();
            byte[] raw = engine.download("GET", new URL(url), "", new byte[0], true);
            int split = indexOfHeaderEnd(raw);
            if (split < 0) return null;
            String head = new String(raw, 0, split, StandardCharsets.UTF_8);
            int status = Integer.parseInt(head.split("\n")[0].trim());
            if (status < 200 || status >= 300) return null;
            byte[] out = new byte[raw.length - split];
            System.arraycopy(raw, split, out, 0, out.length);
            return out;
        } catch (Exception e) {
            return null;
        }
    }

    private static int indexOfHeaderEnd(byte[] raw) {
        for (int i = 0; i + 1 < raw.length; i++) {
            if (raw[i] == '\n' && raw[i + 1] == '\n') return i + 2;
        }
        return -1;
    }

    private int timeout(int limit) throws IOException {
        long left = (deadline - System.nanoTime()) / 1_000_000;
        if (left <= 0 || Thread.currentThread().isInterrupted())
            throw new IOException("Carga interrumpida");
        return (int) Math.min(limit, left);
    }

    private static synchronized String cookieHeader(URL url) {
        LinkedHashMap<String, String> jar = COOKIES.get(url.getHost());
        if (jar == null || jar.isEmpty()) return null;
        StringBuilder out = new StringBuilder();
        for (Map.Entry<String, String> e : jar.entrySet()) {
            if (out.length() > 0) out.append("; ");
            out.append(e.getKey()).append('=').append(e.getValue());
        }
        return out.toString();
    }

    private static synchronized void storeCookies(URL url, List<String> setCookie) {
        if (setCookie == null) return;
        LinkedHashMap<String, String> jar =
            COOKIES.computeIfAbsent(url.getHost(), k -> new LinkedHashMap<>());
        for (String header : setCookie) {
            String pair = header.split(";", 2)[0].trim();
            int eq = pair.indexOf('=');
            if (eq > 0) jar.put(pair.substring(0, eq).trim(), pair.substring(eq + 1).trim());
        }
        while (jar.size() > 200) jar.remove(jar.keySet().iterator().next());
    }

    private byte[] download(String method, URL url, String headers, byte[] body,
                            boolean follow) throws IOException {
        for (int hop = 0; hop < 10; hop++) {
            if (--requests < 0 || remaining <= 0) throw new IOException("Página demasiado grande");
            if (!("https".equals(url.getProtocol()) || "http".equals(url.getProtocol()))
                    || url.getHost().isEmpty() || url.getUserInfo() != null)
                throw new IOException("Dirección no admitida");
            HttpURLConnection conn = (HttpURLConnection) url.openConnection();
            try {
                conn.setInstanceFollowRedirects(false);
                conn.setConnectTimeout(timeout(8000));
                conn.setReadTimeout(timeout(20000));
                conn.setRequestMethod(method);
                conn.setRequestProperty("User-Agent", UA);
                conn.setRequestProperty("Accept-Language", "es-ES,es;q=0.9");
                conn.setRequestProperty("Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,"
                    + "image/avif,image/webp,image/png,image/jpeg,*/*;q=0.8");
                conn.setRequestProperty("Accept-Encoding", "gzip");
                String cookies = cookieHeader(url);
                if (cookies != null) conn.setRequestProperty("Cookie", cookies);
                if (headers != null) {
                    for (String line : headers.split("\n")) {
                        int colon = line.indexOf(':');
                        if (colon > 0) {
                            String name = line.substring(0, colon).trim();
                            // UA/language/cookies are owned by the transport.
                            if (!name.equalsIgnoreCase("User-Agent")
                                    && !name.equalsIgnoreCase("Accept-Language")
                                    && !name.equalsIgnoreCase("Host")
                                    && !name.equalsIgnoreCase("Content-Length")) {
                                conn.setRequestProperty(name, line.substring(colon + 1).trim());
                            }
                        }
                    }
                }
                if (body != null && body.length > 0) {
                    conn.setDoOutput(true);
                    try (OutputStream out = conn.getOutputStream()) {
                        out.write(body);
                    }
                }
                int code = conn.getResponseCode();
                storeCookies(url, conn.getHeaderFields().get("Set-Cookie"));
                String location = conn.getHeaderField("Location");
                if (location == null) location = "";
                if (follow && !location.isEmpty() && (code == 301 || code == 302 ||
                        code == 303 || code == 307 || code == 308)) {
                    url = new URL(url, location);
                    if (code == 303) { method = "GET"; body = new byte[0]; }
                    continue;
                }
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                StringBuilder head = new StringBuilder();
                head.append(code).append('\n');
                for (Map.Entry<String, List<String>> e : conn.getHeaderFields().entrySet()) {
                    if (e.getKey() == null) continue;
                    for (String value : e.getValue()) {
                        head.append(e.getKey()).append(": ")
                            .append(value.replace('\n', ' ').replace('\r', ' ')).append('\n');
                    }
                }
                head.append('\n');
                out.write(head.toString().getBytes(StandardCharsets.UTF_8));
                InputStream raw = code >= 400 ? conn.getErrorStream() : conn.getInputStream();
                if (raw != null) {
                    InputStream in = "gzip".equalsIgnoreCase(conn.getContentEncoding())
                        ? new java.util.zip.GZIPInputStream(raw) : raw;
                    try (in) {
                        byte[] buffer = new byte[16384];
                        int n;
                        while ((n = in.read(buffer)) != -1) {
                            timeout(20000);
                            remaining -= n;
                            if (remaining < 0 || out.size() + n > 16 * 1024 * 1024)
                                throw new IOException("Recurso demasiado grande");
                            out.write(buffer, 0, n);
                        }
                    }
                }
                return out.toByteArray();
            } finally {
                conn.disconnect();
            }
        }
        throw new IOException("Demasiadas redirecciones");
    }
}
