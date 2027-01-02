package kbato.voxel;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.view.MotionEvent;
import android.view.View;

/**
 * Draws the touch controls and reads fingers. A finger on the left half is a
 * stick centred where it lands; one on the right half is the game's button.
 * They hide while a controller is used. The drawing thread calls
 * {@link #take}; the rest is for the main thread.
 */
final class Controls extends View {
    private static final float RADIUS = 52;
    private static final int NONE = -1;

    /** Where the game is drawn, and what the screen's shape takes off this view. */
    final Rect picture = new Rect(), safe = new Rect();
    private final float unit = getResources().getDisplayMetrics().density;
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private boolean menuOpen, playing, padInUse, across;
    private int stickFinger = NONE, buttonFinger = NONE;
    private float stickX, stickY;

    // Read by the drawing thread too, so only touched while holding this.
    private float outX, outY;
    private int held, pressed, tapX, tapY;
    private boolean tapped;

    /** The fingers' part of a frame's input. */
    static final class State {
        float x, y;
        int buttons, tapX, tapY;
        boolean tapped;
    }

    Controls(Context context) {
        super(context);
        paint.setTypeface(Typeface.create(Typeface.MONOSPACE, Typeface.BOLD));
        paint.setTextAlign(Paint.Align.CENTER);
    }

    /** What the fingers did since last asked. */
    synchronized void take(State out) {
        out.x = outX;
        out.y = outY;
        out.buttons = held | pressed;
        out.tapped = tapped;
        out.tapX = tapX;
        out.tapY = tapY;
        pressed = 0;
        tapped = false;
    }

    void show(boolean nowPlaying, boolean nowMenu) {
        if (nowMenu != menuOpen) {
            menuOpen = nowMenu;
            release();
        }
        if (nowPlaying != playing) {
            playing = nowPlaying;
            invalidate();
        }
    }

    void setPadInUse(boolean on) {
        if (on == padInUse) return;
        padInUse = on;
        if (on) release();
        invalidate();
    }

    void release() {
        stickFinger = buttonFinger = NONE;
        synchronized (this) {
            outX = outY = 0;
            held = pressed = 0;
            tapped = false;
        }
        invalidate();
    }

    private float restX() {
        return Math.max(safe.left, 12 * unit) + (RADIUS + 18) * unit;
    }

    private float restY() {
        return getHeight() - Math.max(safe.bottom, 12 * unit) - (RADIUS + 18) * unit;
    }

    private RectF button(int i) {
        float x = Math.max(safe.left, 12 * unit) + i * 76 * unit;
        float y = getHeight() > getWidth() ? picture.bottom + 10 * unit : safe.top + 30 * unit;
        return new RectF(x, y, x + 68 * unit, y + 34 * unit);
    }

    private boolean on(int i, float x, float y) {
        RectF r = button(i);
        r.inset(-4 * unit, -8 * unit);
        return r.contains(x, y);
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        int i = e.getActionIndex(), id = e.getPointerId(i);
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN:
                down(id, e.getX(i), e.getY(i));
                break;
            case MotionEvent.ACTION_MOVE:
                int at = stickFinger == NONE ? -1 : e.findPointerIndex(stickFinger);
                if (at >= 0) move(e.getX(at), e.getY(at));
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP:
                up(id);
                break;
            case MotionEvent.ACTION_CANCEL:
                release();
                break;
            default:
        }
        invalidate();
        return true;
    }

    private synchronized void down(int id, float x, float y) {
        setPadInUse(false);
        if (menuOpen) {
            tapped = true;
            tapX = (int) Math.floor(x - picture.left);
            tapY = (int) Math.floor(y - picture.top);
        } else if (on(0, x, y)) {
            pressed |= Native.BACK;
        } else if (on(1, x, y)) {
            pressed |= Native.RB;
        } else if (x < getWidth() / 2f) {
            if (stickFinger == NONE) {
                stickFinger = id;
                stickX = x;
                stickY = y;
            }
        } else if (buttonFinger == NONE) {
            buttonFinger = id;
            held |= Native.A;
            // A tap shorter than a frame still counts.
            pressed |= Native.A;
        }
    }

    private synchronized void move(float x, float y) {
        float reach = Game.STICK_REACH * unit;
        float dx = x - stickX, dy = Game.STICK == Game.SIDEWAYS ? 0 : y - stickY;
        float far = (float) Math.hypot(dx, dy);
        if (far > reach) {
            // The stick follows, so turning back is always a short move.
            stickX += dx * (1 - reach / far);
            stickY += dy * (1 - reach / far);
            dx *= reach / far;
            dy *= reach / far;
        }
        if (Game.STICK == Game.FOUR_WAYS) {
            // As the cabinet's stick. It changes between across and up only
            // when clearly past the corner.
            if (Math.abs(dx) > Math.abs(dy) * (across ? 0.8f : 1.25f)) across = true;
            else if (Math.abs(dy) > Math.abs(dx) * (across ? 1.25f : 0.8f)) across = false;
            if (across) dy = 0;
            else dx = 0;
        }
        outX = dx / reach;
        outY = -dy / reach;
    }

    private synchronized void up(int id) {
        if (id == stickFinger) {
            stickFinger = NONE;
            outX = outY = 0;
        }
        if (id == buttonFinger) {
            buttonFinger = NONE;
            held &= ~Native.A;
        }
    }

    private void label(Canvas canvas, String text, float x, float y, float size) {
        paint.setStyle(Paint.Style.FILL);
        paint.setColor(0xCCFFFFFF);
        paint.setTextSize(size * unit);
        canvas.drawText(text, x, y - (paint.ascent() + paint.descent()) / 2, paint);
    }

    private void circle(Canvas canvas, float x, float y, float r, float fill) {
        paint.setStyle(Paint.Style.FILL);
        paint.setColor((int) (fill * 255) << 24 | 0xFFFFFF);
        canvas.drawCircle(x, y, r * unit, paint);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(2 * unit);
        paint.setColor(0x73FFFFFF);
        canvas.drawCircle(x, y, r * unit, paint);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (menuOpen || padInUse) return;
        String[] names = {"MENU", "VIEW"};
        for (int i = 0; i < names.length; i++) {
            RectF r = button(i);
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(0x59000000);
            canvas.drawRoundRect(r, 10 * unit, 10 * unit, paint);
            label(canvas, names[i], r.centerX(), r.centerY(), 14);
        }
        boolean moving = stickFinger != NONE;
        float x = moving ? stickX : restX(), y = moving ? stickY : restY();
        float reach = Game.STICK_REACH * unit;
        circle(canvas, x, y, RADIUS, 0.08f);
        circle(canvas, x + outX * reach, y - outY * reach, 22, moving ? 0.4f : 0.2f);
        float right = getWidth() - Math.max(safe.right, 12 * unit) - (RADIUS + 18) * unit;
        circle(canvas, right, restY(), RADIUS, buttonFinger != NONE ? 0.4f : 0.15f);
        label(canvas, playing ? Game.BUTTON : "START", right, restY(), 18);
    }
}
