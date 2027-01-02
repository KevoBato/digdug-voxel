package kbato.voxel;

import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.util.Log;

/** Plays the game's sound on a thread of its own while the game is on screen. */
final class Sound extends Thread {
    private volatile boolean running = true;

    Sound() {
        super("sound");
    }

    private static AudioTrack track() {
        int least = AudioTrack.getMinBufferSize(Game.SAMPLE_RATE, AudioFormat.CHANNEL_OUT_MONO,
                AudioFormat.ENCODING_PCM_FLOAT);
        return new AudioTrack.Builder()
                .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
                .setAudioFormat(new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                        .setSampleRate(Game.SAMPLE_RATE).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                .setBufferSizeInBytes(Math.max(least, 4096))
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .build();
    }

    @Override
    public void run() {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_URGENT_AUDIO);
        float[] samples = new float[Game.SAMPLE_RATE / 200];
        while (running) {
            AudioTrack track = null;
            try {
                track = track();
                track.play();
                // A failed write means the speaker went away: start again.
                int wrote = 0;
                while (running && wrote >= 0) {
                    Native.sound(samples, samples.length);
                    wrote = track.write(samples, 0, samples.length, AudioTrack.WRITE_BLOCKING);
                }
            } catch (RuntimeException e) {
                Log.w("voxel", "no sound", e);
            }
            if (track != null) track.release();
            if (running) android.os.SystemClock.sleep(500);
        }
    }

    /** Returns once nothing more will be asked of the game. */
    void end() {
        running = false;
        boolean interrupted = false;
        while (true) {
            try {
                join();
                break;
            } catch (InterruptedException e) {
                interrupted = true;
            }
        }
        if (interrupted) Thread.currentThread().interrupt();
    }
}
