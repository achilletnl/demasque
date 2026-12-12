package com.prisme.clavier;

import android.view.Choreographer;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.WindowInsets;

/** Surface où Rust dessine le clavier ; transmet les touchers et cadence les images. */
final class ClavierVue extends SurfaceView implements SurfaceHolder.Callback, Choreographer.FrameCallback {
    private final ClavierService s;
    private boolean posted;
    private int bottom;

    ClavierVue(ClavierService s) {
        super(s);
        this.s = s;
        // Surface transparente posée au-dessus de la fenêtre : aucun fond derrière les touches.
        setZOrderOnTop(true);
        getHolder().setFormat(android.graphics.PixelFormat.TRANSLUCENT);
        getHolder().addCallback(this);
        setHapticFeedbackEnabled(true);
    }

    void kick() {
        if (!posted) {
            posted = true;
            Choreographer.getInstance().postFrameCallback(this);
        }
    }

    @Override
    public void doFrame(long t) {
        posted = false;
        if (s.h != 0 && s.nFrame(s.h)) kick();
    }

    @SuppressWarnings("deprecation")
    @Override
    public WindowInsets onApplyWindowInsets(WindowInsets in) {
        int b = in.getSystemWindowInsetBottom();
        if (b != bottom) {
            bottom = b;
            requestLayout();
        }
        return super.onApplyWindowInsets(in);
    }

    @Override
    protected void onMeasure(int ws, int hs) {
        setMeasuredDimension(MeasureSpec.getSize(ws), s.nHeight(s.h) + bottom);
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        s.nSurface(s.h, holder.getSurface());
        kick();
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int w, int height) {
        s.nSize(s.h, w, height, bottom);
        kick();
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        s.nSurface(s.h, null);
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        int a = e.getActionMasked();
        if (a == MotionEvent.ACTION_MOVE) {
            for (int i = 0; i < e.getPointerCount(); i++) {
                s.nTouch(s.h, a, e.getPointerId(i), e.getX(i), e.getY(i));
            }
        } else {
            int i = e.getActionIndex();
            s.nTouch(s.h, a, e.getPointerId(i), e.getX(i), e.getY(i));
        }
        kick();
        return true;
    }
}
