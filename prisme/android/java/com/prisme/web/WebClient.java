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

/** Évènements de navigation d'un onglet, relayés à Rust. */
final class WebClient extends WebViewClient {
    private final WebActivity a;
    final int id;

    WebClient(WebActivity a, int id) {
        this.a = a;
        this.id = id;
    }

    @Override
    public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest req) {
        Uri u = req.getUrl();
        String scheme = u.getScheme() == null ? "" : u.getScheme();
        switch (scheme) {
            case "http": case "https": case "about": case "data": case "javascript": case "file": case "blob":
                return false;
        }
        // Autres liens (tel:, mailto:, intent:, applis) : on les confie à Android.
        try {
            Intent i = Intent.parseUri(u.toString(), Intent.URI_INTENT_SCHEME);
            i.addCategory(Intent.CATEGORY_BROWSABLE);
            i.setComponent(null);
            i.setSelector(null);
            a.startActivity(i);
        } catch (Exception e) {
            if ("intent".equals(scheme)) {
                try {
                    String fb = Intent.parseUri(u.toString(), Intent.URI_INTENT_SCHEME).getStringExtra("browser_fallback_url");
                    if (fb != null) v.loadUrl(fb);
                } catch (Exception ignored) {
                }
            }
        }
        return true;
    }

    @Override
    public void onPageStarted(WebView v, String url, Bitmap icon) {
        if (a.h == 0) return;
        a.nPageStarted(a.h, id, url);
        a.kick();
    }

    @Override
    public void onPageFinished(WebView v, String url) {
        if (a.h == 0) return;
        a.nPageFinished(a.h, id, url, v.getTitle());
        a.kick();
    }

    @Override
    public void doUpdateVisitedHistory(WebView v, String url, boolean reload) {
        if (a.h == 0) return;
        a.nUrl(a.h, id, url, v.canGoBack(), v.canGoForward());
        a.kick();
    }
}
