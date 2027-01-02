package kbato.voxel;

/** The game library. See android/bridge.c. */
final class Native {
    static {
        System.loadLibrary("game");
    }

    // Buttons, as in src/pad.rs.
    static final int A = 1, B = 1 << 1, X = 1 << 2, Y = 1 << 3, LB = 1 << 4, RB = 1 << 5, LT = 1 << 6, RT = 1 << 7,
            BACK = 1 << 8, START = 1 << 9, L3 = 1 << 10, R3 = 1 << 11,
            UP = 1 << 12, DOWN = 1 << 13, LEFT = 1 << 14, RIGHT = 1 << 15;
    /** What {@link #frame} returns, added up. */
    static final int PLAYING = 1, MENU_OPEN = 2;

    private Native() {}

    static native String open(String folder);
    static native String install(String zip, String folder);
    static native int frame(int buttons, int pad, float lx, float ly, float rx, float ry, boolean tapped, int tapX,
            int tapY, int left, int top, int right, int bottom, float dt, int w, int h);
    static native String error();
    static native void lost();
    static native void pause();
    static native void sound(float[] out, int count);
    static native boolean drawTest(int w, int h);
}
