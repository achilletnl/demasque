package com.prisme.web;

import android.app.Activity;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.util.SparseArray;
import android.view.Choreographer;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.PixelCopy;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.webkit.CookieManager;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

/** Surface transparente au-dessus de la page, où Rust dessine l'interface en verre. */
final class Overlay extends SurfaceView implements SurfaceHolder.Callback {
    private final WebActivity a;
    private boolean mine;

    Overlay(WebActivity a) {
        super(a);
        this.a = a;
        setZOrderOnTop(true);
        getHolder().setFormat(PixelFormat.TRANSLUCENT);
        getHolder().addCallback(this);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    @Override
    public void surfaceCreated(SurfaceHolder sh) {
        if (a.h != 0) a.nSurface(a.h, sh.getSurface());
        a.kick();
    }

    @Override
    public void surfaceChanged(SurfaceHolder sh, int f, int w, int height) {
        if (a.h != 0) a.nSize(a.h, w, height);
        a.kick();
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder sh) {
        if (a.h != 0) a.nSurface(a.h, null);
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        if (a.h == 0) return false;
        int act = e.getActionMasked();
        if (act == MotionEvent.ACTION_DOWN) {
            // Hors des boutons en verre, le toucher descend jusqu'à la page.
            mine = a.nHit(a.h, e.getX(), e.getY());
            if (!mine) return false;
        }
        if (!mine) return false;
        if (act == MotionEvent.ACTION_MOVE) {
            for (int i = 0; i < e.getPointerCount(); i++) {
                a.nTouch(a.h, act, e.getPointerId(i), e.getX(i), e.getY(i));
            }
        } else {
            int i = e.getActionIndex();
            a.nTouch(a.h, act, e.getPointerId(i), e.getX(i), e.getY(i));
        }
        a.kick();
        return true;
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return true;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI;
        info.imeOptions = EditorInfo.IME_ACTION_GO | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN;
        return new Saisie(this, a);
    }
}
