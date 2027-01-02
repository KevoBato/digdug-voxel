package kbato.voxel;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.graphics.Rect;
import android.hardware.input.InputManager;
import android.media.AudioManager;
import android.net.Uri;
import android.opengl.GLSurfaceView;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.util.Log;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

/** The Android app around the game: screen, controls, sound and ROM import. */
public final class MainActivity extends Activity implements GLSurfaceView.Renderer, InputManager.InputDeviceListener {
    private static final int CHOOSE = 1;
    private static final long MOST_BYTES = 32 << 20;

    private final Pad pad = new Pad();
    private final Pad.State padState = new Pad.State();
    private final Controls.State touch = new Controls.State();
    private GLSurfaceView screen;
    private Controls controls;
    private LinearLayout setup;
    private TextView message;
    private Button choose;
    private Sound sound;
    /** A file just chosen didn't work, and the message says why. */
    private boolean refused;
    private boolean drawTest;
    private volatile boolean ready;
    /** When the last frame was, or 0 after a break. */
    private volatile long last;
    // For the drawing thread.
    private int width, height, lastState;
    private boolean tested;

    /** Lays the picture out: above the controls when upright, or else all of the screen. */
    private final class Root extends ViewGroup {
        Root() {
            super(MainActivity.this);
        }

        @Override
        protected void onMeasure(int w, int h) {
            setMeasuredDimension(MeasureSpec.getSize(w), MeasureSpec.getSize(h));
        }

        @Override
        protected void onLayout(boolean changed, int l, int t, int r, int b) {
            int w = r - l, h = b - t;
            Rect p = controls.picture;
            p.set(0, 0, w, h);
            if (h > w) {
                int tall = (int) Math.min(w * 288L / 224, h * 68L / 100);
                p.set(0, controls.safe.top, w, controls.safe.top + tall);
            }
            place(screen, p.left, p.top, p.width(), p.height());
            place(controls, 0, 0, w, h);
            int margin = Math.min(w, h) / 12;
            place(setup, margin, margin, w - 2 * margin, h - 2 * margin);
            controls.invalidate();
        }

        private void place(View v, int x, int y, int w, int h) {
            v.measure(MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
                    MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY));
            v.layout(x, y, x + w, y + h);
        }

        @Override
        public WindowInsets onApplyWindowInsets(WindowInsets insets) {
            if (Build.VERSION.SDK_INT >= 28) {
                DisplayCutout cut = insets.getDisplayCutout();
                if (cut == null) controls.safe.setEmpty();
                else controls.safe.set(cut.getSafeInsetLeft(), cut.getSafeInsetTop(), cut.getSafeInsetRight(),
                        cut.getSafeInsetBottom());
                requestLayout();
            }
            return insets;
        }
    }

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        setVolumeControlStream(AudioManager.STREAM_MUSIC);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams p = getWindow().getAttributes();
            p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(p);
        }
        drawTest = getIntent().getBooleanExtra("draw-test", false);
        screen = new GLSurfaceView(this);
        screen.setEGLContextClientVersion(3);
        screen.setEGLConfigChooser(8, 8, 8, 0, 24, 0);
        screen.setPreserveEGLContextOnPause(true);
        screen.setRenderer(this);
        screen.setVisibility(View.GONE);
        screen.setKeepScreenOn(true);
        controls = new Controls(this);
        controls.setVisibility(View.GONE);

        message = new TextView(this);
        message.setTextColor(0xFFFFFFFF);
        message.setTextSize(16);
        message.setGravity(Gravity.CENTER);
        choose = new Button(this);
        choose.setText("Choose " + Game.ZIP);
        choose.setOnClickListener(v -> chooseZip());
        setup = new LinearLayout(this);
        setup.setOrientation(LinearLayout.VERTICAL);
        setup.setGravity(Gravity.CENTER);
        setup.addView(message, new LinearLayout.LayoutParams(-1, -2));
        LinearLayout.LayoutParams below = new LinearLayout.LayoutParams(-2, -2);
        below.topMargin = (int) (16 * getResources().getDisplayMetrics().density);
        setup.addView(choose, below);

        ViewGroup root = new Root();
        root.setBackgroundColor(0xFF000000);
        root.addView(screen);
        root.addView(controls);
        root.addView(setup);
        setContentView(root);
        getSystemService(InputManager.class).registerInputDeviceListener(this, new Handler(getMainLooper()));
        // A handheld's own buttons are there from the start.
        controls.setPadInUse(pad.find());
    }

    /** Where a zip can be put without the app's help, such as from a computer. */
    private File shared() {
        File folder = getExternalFilesDir(null);
        return folder == null ? null : new File(folder, Game.ZIP);
    }

    private void openGame() {
        String folder = getFilesDir().getPath();
        String wrong = drawTest ? null : Native.open(folder);
        File zip = shared();
        boolean found = false;
        if (wrong != null && zip != null && zip.isFile()) {
            found = true;
            wrong = Native.install(zip.getPath(), folder);
            if (wrong == null) wrong = Native.open(folder);
        }
        if (wrong == null) {
            ready = true;
            setup.setVisibility(View.GONE);
            screen.setVisibility(View.VISIBLE);
            controls.setVisibility(drawTest ? View.GONE : View.VISIBLE);
        } else if (found) {
            ask("The " + Game.ZIP + " in\n" + zip.getParent() + "\ndidn't work.\n" + wrong);
        } else {
            ask(Game.NEEDS + "\n\nChoose your " + Game.ZIP + " to begin."
                    + (zip == null ? "" : " Or copy it to\n" + zip.getParent() + "\nand open the game again."));
        }
    }

    private void ask(String text) {
        ready = false;
        screen.setVisibility(View.GONE);
        controls.setVisibility(View.GONE);
        setup.setVisibility(View.VISIBLE);
        message.setText(text);
        choose.requestFocus();
    }

    private void chooseZip() {
        Intent open = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
        try {
            startActivityForResult(open, CHOOSE);
        } catch (ActivityNotFoundException e) {
            File zip = shared();
            message.setText("This device has no file chooser." + (zip == null ? "" : " Copy the file to\n" + zip));
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request != CHOOSE || result != RESULT_OK || data == null || data.getData() == null) return;
        File copy = new File(getCacheDir(), "chosen.zip");
        String wrong;
        try {
            copy(data.getData(), copy);
            wrong = Native.install(copy.getPath(), getFilesDir().getPath());
        } catch (IOException | SecurityException e) {
            wrong = String.valueOf(e.getMessage());
        }
        copy.delete();
        // `onResume` comes next, and opens the game.
        refused = wrong != null;
        if (refused) message.setText("That file didn't work.\n" + wrong);
    }

    private void copy(Uri from, File to) throws IOException {
        try (InputStream in = getContentResolver().openInputStream(from); OutputStream out = new FileOutputStream(to)) {
            if (in == null) throw new IOException("It could not be opened.");
            byte[] some = new byte[1 << 16];
            long all = 0;
            for (int n; (n = in.read(some)) > 0; out.write(some, 0, n)) {
                if ((all += n) > MOST_BYTES) throw new IOException("It is too big.");
            }
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (!ready && !refused) openGame();
        refused = false;
        last = 0;
        screen.onResume();
        if (ready && !drawTest) startSound();
    }

    @Override
    protected void onPause() {
        super.onPause();
        controls.release();
        pad.release();
        // Once this returns, nothing is drawn until `onResume`.
        screen.onPause();
        stopSound();
        Native.pause();
    }

    @Override
    protected void onDestroy() {
        getSystemService(InputManager.class).unregisterInputDeviceListener(this);
        super.onDestroy();
    }

    private void startSound() {
        if (sound != null) return;
        sound = new Sound();
        sound.start();
    }

    private void stopSound() {
        if (sound != null) sound.end();
        sound = null;
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) {
            // Letting go may not be reported to a window without focus.
            pad.release();
            return;
        }
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                | View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }

    // ------------------------------------------------------------ controllers

    @Override
    public boolean dispatchKeyEvent(KeyEvent e) {
        if (!ready || drawTest || !pad.key(e)) return super.dispatchKeyEvent(e);
        if (e.isFromSource(InputDevice.SOURCE_GAMEPAD) || e.isFromSource(InputDevice.SOURCE_JOYSTICK))
            controls.setPadInUse(true);
        return true;
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent e) {
        if (!ready || !e.isFromSource(InputDevice.SOURCE_JOYSTICK) || e.getAction() != MotionEvent.ACTION_MOVE)
            return super.dispatchGenericMotionEvent(e);
        if (pad.move(e)) controls.setPadInUse(true);
        return true;
    }

    @Override
    public void onInputDeviceAdded(int id) {
        pad.find();
    }

    @Override
    public void onInputDeviceChanged(int id) {
        pad.find();
    }

    @Override
    public void onInputDeviceRemoved(int id) {
        if (!pad.find()) controls.setPadInUse(false);
    }

    // ---------------------------------------------------------------- drawing

    @Override
    public void onSurfaceCreated(GL10 gl, EGLConfig config) {
        Native.lost();
        last = 0;
        tested = false;
    }

    @Override
    public void onSurfaceChanged(GL10 gl, int w, int h) {
        width = w;
        height = h;
        tested = false;
    }

    @Override
    public void onDrawFrame(GL10 gl) {
        if (!ready) return;
        if (drawTest) {
            boolean ok = Native.drawTest(width, height);
            if (!tested) Log.i("voxel", "draw test " + width + "x" + height + ": " + (ok ? "passed" : Native.error()));
            tested = true;
            return;
        }
        long now = System.nanoTime();
        float dt = last == 0 ? 1f / 60 : (now - last) / 1e9f;
        last = now;
        pad.take(padState);
        controls.take(touch);
        boolean stick = touch.x != 0 || touch.y != 0;
        boolean wide = controls.getWidth() > controls.getHeight();
        Rect safe = controls.safe;
        int state = Native.frame(padState.buttons | touch.buttons, padState.kind, stick ? touch.x : padState.lx,
                stick ? touch.y : padState.ly, padState.rx, padState.ry, touch.tapped, touch.tapX, touch.tapY,
                wide ? safe.left : 0, wide ? safe.top : 0, wide ? safe.right : 0, wide ? safe.bottom : 0, dt, width,
                height);
        if (state < 0) {
            ready = false;
            String why = Native.error();
            Log.e("voxel", "graphics: " + why);
            runOnUiThread(() -> ask("The graphics didn't start.\n" + why));
        } else if (state != lastState) {
            lastState = state;
            runOnUiThread(() -> controls.show((state & Native.PLAYING) != 0, (state & Native.MENU_OPEN) != 0));
        }
    }
}
