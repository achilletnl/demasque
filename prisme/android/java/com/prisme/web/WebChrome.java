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

/** Progression, titre, plein écran vidéo et choix de fichiers d'un onglet. */
final class WebChrome extends WebChromeClient {
    private final WebActivity a;
    final int id;

    WebChrome(WebActivity a, int id) {
        this.a = a;
        this.id = id;
    }

    @Override
    public void onProgressChanged(WebView v, int p) {
        if (a.h == 0) return;
        a.nProgress(a.h, id, p);
        a.kick();
    }

    @Override
    public void onReceivedTitle(WebView v, String title) {
        if (a.h == 0) return;
        a.nTitle(a.h, id, title);
        a.kick();
    }

    @Override
    public void onShowCustomView(View view, CustomViewCallback done) {
        if (a.fullscreen != null) a.exitFullscreen();
        a.fullscreen = view;
        a.fullscreenDone = done;
        a.overlay.setVisibility(View.GONE);
        a.root.addView(view, new FrameLayout.LayoutParams(-1, -1));
    }

    @Override
    public void onHideCustomView() {
        a.exitFullscreen();
    }

    @Override
    public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> cb, FileChooserParams params) {
        if (a.filePick != null) a.filePick.onReceiveValue(null);
        a.filePick = cb;
        try {
            a.startActivityForResult(params.createIntent(), 7);
        } catch (ActivityNotFoundException e) {
            a.filePick = null;
            return false;
        }
        return true;
    }
}
