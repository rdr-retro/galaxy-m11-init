package es.raul.asteroid.camara;

import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.media.MediaMuxer;
import android.util.Size;
import android.view.Surface;
import java.io.File;
import java.io.IOException;
import java.util.ArrayList;

/** Entrada directa desde Camera2. No se decodifican JPEG ni se copian píxeles en Java. */
final class HardwareVideo {
    final int width, height, rotation, bitrate;
    final String name;
    private MediaCodec codec;
    private MediaMuxer mux;
    private Surface input;
    private volatile boolean stopping;
    private Thread drain;
    private int frames;

    private HardwareVideo(Size size, String name, int rotation, int bitrate) {
        width = size.getWidth();
        height = size.getHeight();
        this.name = name;
        this.rotation = rotation;
        this.bitrate = bitrate;
    }

    static HardwareVideo[] options(CameraCharacteristics camera) {
        StreamConfigurationMap map = camera.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        if (map == null) return new HardwareVideo[0];
        Size[] sizes = map.getOutputSizes(MediaCodec.class);
        MediaCodecInfo[] codecs = new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos();
        Integer sensor = camera.get(CameraCharacteristics.SENSOR_ORIENTATION);
        ArrayList<HardwareVideo> result = new ArrayList<>();
        for (Size s : sizes) {
            int w = s.getWidth(), h = s.getHeight();
            if (w > 1920 || h > 1080 || w < 320 || h < 240) continue;
            for (MediaCodecInfo c : codecs) {
                if (!c.isEncoder() || !c.isHardwareAccelerated() || c.isSoftwareOnly() || c.isAlias()) continue;
                MediaCodecInfo.CodecCapabilities caps;
                try { caps = c.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC); }
                catch (IllegalArgumentException unsupported) { continue; }
                boolean surface = false;
                for (int color : caps.colorFormats)
                    if (color == MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface) surface = true;
                MediaCodecInfo.VideoCapabilities video = caps.getVideoCapabilities();
                if (!surface || video == null || !video.areSizeAndRateSupported(w,h,30)) continue;
                result.add(new HardwareVideo(s, c.getName(), sensor == null ? 0 : sensor,
                        video.getBitrateRange().clamp(w*h*5)));
                break;
            }
        }
        result.sort((a,b) -> Integer.compare(b.width*b.height, a.width*a.height));
        return result.toArray(new HardwareVideo[0]);
    }

    HardwareVideo copy() {
        return new HardwareVideo(new Size(width,height),name,rotation,bitrate);
    }

    Surface start(File file, int orientation, Runnable error) throws IOException {
        try {
            codec = MediaCodec.createByCodecName(name);
            MediaFormat f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC,width,height);
            f.setInteger(MediaFormat.KEY_COLOR_FORMAT,MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
            f.setInteger(MediaFormat.KEY_BIT_RATE,bitrate);
            f.setInteger(MediaFormat.KEY_FRAME_RATE,30);
            f.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL,1);
            codec.configure(f,null,null,MediaCodec.CONFIGURE_FLAG_ENCODE);
            input = codec.createInputSurface();
            mux = new MediaMuxer(file.getAbsolutePath(),MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);
            mux.setOrientationHint(orientation);
            codec.start();
            drain = new Thread(() -> write(error),"camara-avc");
            drain.start();
            return input;
        } catch (IOException | RuntimeException e) {
            release();
            throw e;
        }
    }

    private void write(Runnable error) {
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        int track = -1;
        long first = -1, deadline = 0;
        try {
            while (true) {
                if (stopping && deadline == 0) {
                    codec.signalEndOfInputStream();
                    deadline = System.nanoTime()+3000000000L;
                }
                if (deadline != 0 && System.nanoTime() > deadline) throw new IOException("Tiempo agotado");
                int index = codec.dequeueOutputBuffer(info, 20000);
                if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    track = mux.addTrack(codec.getOutputFormat());
                    mux.start();
                } else if (index >= 0) {
                    try {
                        if (info.size > 0 && (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) {
                            if (first < 0) first = info.presentationTimeUs;
                            info.presentationTimeUs -= first;
                            mux.writeSampleData(track,codec.getOutputBuffer(index),info);
                            frames++;
                        }
                    } finally { codec.releaseOutputBuffer(index,false); }
                    if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
                }
            }
            if (track >= 0) mux.stop();
        } catch (Exception e) {
            frames = 0;
            android.util.Log.e("Camara","Fallo H.264",e);
            if (!stopping) error.run();
        } finally { release(); }
    }

    int finish() throws InterruptedException {
        stopping = true;
        drain.join(5000);
        return drain.isAlive() ? 0 : frames;
    }

    private void release() {
        try { if (codec != null) codec.release(); }
        finally {
            if (input != null) input.release();
            if (mux != null) mux.release();
        }
    }
}
