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

/** Relaye le clavier (n'importe lequel, Prisme Clavier compris) vers la saisie Rust. */
final class Saisie extends BaseInputConnection {
    private final WebActivity a;

    Saisie(View v, WebActivity a) {
        super(v, false);
        this.a = a;
    }

    @Override
    public boolean commitText(CharSequence t, int pos) {
        if (a.h != 0) a.nText(a.h, t.toString());
        a.kick();
        return true;
    }

    @Override
    public boolean setComposingText(CharSequence t, int pos) {
        if (a.h != 0) a.nComposing(a.h, t.toString());
        a.kick();
        return true;
    }

    @Override
    public boolean finishComposingText() {
        if (a.h != 0) a.nFinishComposing(a.h);
        a.kick();
        return true;
    }

    @Override
    public boolean deleteSurroundingText(int before, int after) {
        if (a.h != 0 && before > 0) a.nDelete(a.h, before);
        a.kick();
        return true;
    }

    @Override
    public CharSequence getTextBeforeCursor(int n, int flags) {
        String s = a.h != 0 ? a.nBefore(a.h) : "";
        if (s == null) s = "";
        return s.length() > n ? s.substring(s.length() - n) : s;
    }

    @Override
    public CharSequence getTextAfterCursor(int n, int flags) {
        return "";
    }

    @Override
    public boolean performEditorAction(int action) {
        if (a.h != 0) a.nEnter(a.h);
        a.kick();
        return true;
    }

    @Override
    public boolean sendKeyEvent(KeyEvent e) {
        if (e.getAction() == KeyEvent.ACTION_DOWN && a.h != 0) {
            switch (e.getKeyCode()) {
                case KeyEvent.KEYCODE_DEL: a.nDelete(a.h, 1); break;
                case KeyEvent.KEYCODE_ENTER: a.nEnter(a.h); break;
                default:
                    int c = e.getUnicodeChar();
                    if (c != 0) a.nText(a.h, String.valueOf((char) c));
            }
            a.kick();
        }
        return true;
    }
}
