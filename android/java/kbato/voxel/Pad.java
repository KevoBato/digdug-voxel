package kbato.voxel;

import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import java.util.Locale;

/** Controllers and keyboards, as the game's buttons. */
final class Pad {
    /** As `PadKind` in src/pad.rs, counted from 1; 0 without a controller. */
    private int kind;
    private int keys, pressed, axes;
    private float lx, ly, rx, ry;

    static final class State {
        int kind, buttons;
        float lx, ly, rx, ry;
    }

    synchronized void take(State out) {
        out.kind = kind;
        out.buttons = keys | pressed | axes;
        out.lx = lx;
        out.ly = ly;
        out.rx = rx;
        out.ry = ry;
        pressed = 0;
    }

    synchronized void release() {
        keys = pressed = axes = 0;
        lx = ly = rx = ry = 0;
    }

    /** Looks for a controller. True if there is one. */
    boolean find() {
        int found = 0;
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice d = InputDevice.getDevice(id);
            // Some phones' other parts call themselves controllers.
            if (d == null || d.isVirtual() || !d.supportsSource(InputDevice.SOURCE_GAMEPAD)
                    || !d.hasKeys(KeyEvent.KEYCODE_BUTTON_A)[0]) continue;
            String name = d.getName().toLowerCase(Locale.ROOT);
            found = name.contains("xbox") || name.contains("x-box") ? 1
                    : name.contains("dual") || name.contains("playstation") || d.getVendorId() == 0x054C ? 2
                    : name.contains("nintendo") || name.contains("joy-con") || d.getVendorId() == 0x057E ? 3 : 4;
            break;
        }
        synchronized (this) {
            kind = found;
            if (found == 0) {
                axes = 0;
                lx = ly = rx = ry = 0;
            }
        }
        return found != 0;
    }

    private static int button(int key) {
        switch (key) {
            case KeyEvent.KEYCODE_BUTTON_A:
            case KeyEvent.KEYCODE_DPAD_CENTER:
            case KeyEvent.KEYCODE_SPACE: return Native.A;
            case KeyEvent.KEYCODE_BUTTON_B: return Native.B;
            case KeyEvent.KEYCODE_BUTTON_X: return Native.X;
            case KeyEvent.KEYCODE_BUTTON_Y: return Native.Y;
            case KeyEvent.KEYCODE_BUTTON_L1: return Native.LB;
            case KeyEvent.KEYCODE_BUTTON_R1: return Native.RB;
            case KeyEvent.KEYCODE_BUTTON_L2: return Native.LT;
            case KeyEvent.KEYCODE_BUTTON_R2: return Native.RT;
            case KeyEvent.KEYCODE_BUTTON_THUMBL: return Native.L3;
            case KeyEvent.KEYCODE_BUTTON_THUMBR: return Native.R3;
            case KeyEvent.KEYCODE_BUTTON_START:
            case KeyEvent.KEYCODE_ENTER: return Native.START;
            case KeyEvent.KEYCODE_BUTTON_SELECT:
            case KeyEvent.KEYCODE_MENU:
            case KeyEvent.KEYCODE_ESCAPE:
            case KeyEvent.KEYCODE_BACK: return Native.BACK;
            case KeyEvent.KEYCODE_DPAD_UP: return Native.UP;
            case KeyEvent.KEYCODE_DPAD_DOWN: return Native.DOWN;
            case KeyEvent.KEYCODE_DPAD_LEFT: return Native.LEFT;
            case KeyEvent.KEYCODE_DPAD_RIGHT: return Native.RIGHT;
            default: return 0;
        }
    }

    /** True if the key is one of the game's. */
    synchronized boolean key(KeyEvent e) {
        int button = button(e.getKeyCode());
        if (button == 0) return false;
        if (e.getAction() == KeyEvent.ACTION_DOWN) {
            keys |= button;
            // A press shorter than a frame still counts.
            if (e.getRepeatCount() == 0) pressed |= button;
        } else {
            keys &= ~button;
        }
        return true;
    }

    /** True if something is held or pushed. */
    synchronized boolean move(MotionEvent e) {
        lx = e.getAxisValue(MotionEvent.AXIS_X);
        ly = -e.getAxisValue(MotionEvent.AXIS_Y);
        rx = e.getAxisValue(MotionEvent.AXIS_Z);
        ry = -e.getAxisValue(MotionEvent.AXIS_RZ);
        float hatX = e.getAxisValue(MotionEvent.AXIS_HAT_X), hatY = e.getAxisValue(MotionEvent.AXIS_HAT_Y);
        float lt = Math.max(e.getAxisValue(MotionEvent.AXIS_LTRIGGER), e.getAxisValue(MotionEvent.AXIS_BRAKE));
        float rt = Math.max(e.getAxisValue(MotionEvent.AXIS_RTRIGGER), e.getAxisValue(MotionEvent.AXIS_GAS));
        axes = (hatX < -0.5f ? Native.LEFT : 0) | (hatX > 0.5f ? Native.RIGHT : 0) | (hatY < -0.5f ? Native.UP : 0)
                | (hatY > 0.5f ? Native.DOWN : 0) | (lt > 0.5f ? Native.LT : 0) | (rt > 0.5f ? Native.RT : 0);
        return axes != 0 || Math.hypot(lx, ly) > 0.4;
    }
}
