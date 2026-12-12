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
import android.webkit.DownloadListener;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

/**
 * Prisme Web : pont Java minimal.
 *
 * Android impose Java pour héberger le moteur web du système (WebView = Chromium).
 * Cette classe se contente d'afficher les WebView, de capturer la page pour le verre
 * (PixelCopy) et de relayer les évènements : toute l'interface et la logique du
 * navigateur sont écrites en Rust (libprisme.so) et dessinées dans une surface
 * transparente posée au-dessus de la page.
 */
public final class WebActivity extends Activity implements Choreographer.FrameCallback,
        View.OnApplyWindowInsetsListener, View.OnScrollChangeListener, DownloadListener, PixelCopy.OnPixelCopyFinishedListener {
    static {
        System.loadLibrary("prisme");
    }

    long h;
    FrameLayout root, holder;
    Overlay overlay;
    private final SparseArray<WebView> tabs = new SparseArray<>();
    private int shown = -1;
    private boolean posted, webVisible;
    View fullscreen;
    WebChromeClient.CustomViewCallback fullscreenDone;
    ValueCallback<Uri[]> filePick;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private Bitmap[] snapBufs = new Bitmap[3];
    private Bitmap snapBmp;
    private int snapTag;
    private float snapX, snapY, snapW, snapH;

    // --------------------------------------------------------------- natives
    native long nCreate(String dir, float density);
    native void nDestroy(long h);
    native void nStart(long h);
    native void nSurface(long h, Object surface);
    native void nSize(long h, int w, int height);
    native void nInsets(long h, int top, int bottom, int ime);
    native void nTouch(long h, int action, int id, float x, float y);
    native boolean nHit(long h, float x, float y);
    native boolean nBack(long h);
    native void nOpen(long h, String url);
    native void nPageStarted(long h, int id, String url);
    native void nPageFinished(long h, int id, String url, String title);
    native void nUrl(long h, int id, String url, boolean back, boolean fwd);
    native void nProgress(long h, int id, int p);
    native void nTitle(long h, int id, String title);
    native void nScroll(long h, int id, int dy);
    native void nSnapshot(long h, int tag, Bitmap b, float x, float y, float w, float height);
    native void nSnapshotFailed(long h);
    native void nText(long h, String s);
    native void nComposing(long h, String s);
    native void nFinishComposing(long h);
    native void nDelete(long h, int n);
    native void nEnter(long h);
    native String nBefore(long h);
    native boolean nFrame(long h);

    @SuppressWarnings("deprecation")
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Window w = getWindow();
        w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
        w.setStatusBarColor(Color.TRANSPARENT);
        w.setNavigationBarColor(Color.TRANSPARENT);
        w.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        if (Build.VERSION.SDK_INT >= 29) w.setNavigationBarContrastEnforced(false);

        root = new FrameLayout(this);
        root.setBackgroundColor(0xff0b0d14);
        holder = new FrameLayout(this);
        holder.setVisibility(View.INVISIBLE);
        root.addView(holder, new FrameLayout.LayoutParams(-1, -1));
        overlay = new Overlay(this);
        root.addView(overlay, new FrameLayout.LayoutParams(-1, -1));
        root.setOnApplyWindowInsetsListener(this);
        setContentView(root);

        h = nCreate(getFilesDir().getAbsolutePath(), getResources().getDisplayMetrics().density);
        nStart(h);
        handleIntent(getIntent());
        kick();
    }

    @SuppressWarnings("deprecation")
    @Override
    public WindowInsets onApplyWindowInsets(View v, WindowInsets in) {
        {
            int top = in.getSystemWindowInsetTop();
            int bottom, ime;
            if (Build.VERSION.SDK_INT >= 30) {
                bottom = in.getInsets(WindowInsets.Type.navigationBars()).bottom;
                ime = in.getInsets(WindowInsets.Type.ime()).bottom;
            } else {
                bottom = in.getStableInsetBottom();
                int sys = in.getSystemWindowInsetBottom();
                ime = sys > bottom ? sys : 0;
            }
            // La page commence sous la barre d'état et remonte au-dessus du clavier.
            holder.setPadding(0, top, 0, ime);
            if (h != 0) nInsets(h, top, bottom, ime);
            kick();
            return in;
        }
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        handleIntent(i);
    }

    private void handleIntent(Intent i) {
        if (i == null || h == 0) return;
        String url = null;
        if (Intent.ACTION_VIEW.equals(i.getAction()) && i.getData() != null) {
            url = i.getData().toString();
        } else if (Intent.ACTION_SEND.equals(i.getAction())) {
            url = i.getStringExtra(Intent.EXTRA_TEXT);
        } else if (Intent.ACTION_WEB_SEARCH.equals(i.getAction())) {
            url = i.getStringExtra("query");
        }
        if (url != null && !url.isEmpty()) {
            nOpen(h, url);
            kick();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        for (int i = 0; i < tabs.size(); i++) tabs.valueAt(i).onResume();
        kick();
    }

    @Override
    protected void onPause() {
        for (int i = 0; i < tabs.size(); i++) tabs.valueAt(i).onPause();
        CookieManager.getInstance().flush();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        for (int i = 0; i < tabs.size(); i++) tabs.valueAt(i).destroy();
        tabs.clear();
        long old = h;
        h = 0;
        nDestroy(old);
        super.onDestroy();
    }

    @SuppressWarnings("deprecation")
    @Override
    public void onBackPressed() {
        if (fullscreen != null) {
            exitFullscreen();
            return;
        }
        if (h == 0 || !nBack(h)) super.onBackPressed();
        kick();
    }

    @SuppressWarnings("deprecation")
    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        if (req == 7 && filePick != null) {
            filePick.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(res, data));
            filePick = null;
        }
    }

    // --------------------------------------------------------------- cadence
    void kick() {
        if (!posted) {
            posted = true;
            Choreographer.getInstance().postFrameCallback(this);
        }
    }

    @Override
    public void doFrame(long t) {
        posted = false;
        if (h != 0 && nFrame(h)) kick();
    }

    // --------------------------------------------------------------- appelé par Rust
    void newTab(int id) {
        WebView v = new WebView(this);
        WebSettings s = v.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setLoadWithOverviewMode(true);
        s.setUseWideViewPort(true);
        s.setSupportZoom(true);
        s.setBuiltInZoomControls(true);
        s.setDisplayZoomControls(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setSupportMultipleWindows(false);
        CookieManager.getInstance().setAcceptThirdPartyCookies(v, true);
        v.setBackgroundColor(Color.WHITE);
        v.setVisibility(View.GONE);
        v.setWebViewClient(new WebClient(this, id));
        v.setWebChromeClient(new WebChrome(this, id));
        v.setTag(id);
        v.setOnScrollChangeListener(this);
        v.setDownloadListener(this);
        tabs.put(id, v);
        holder.addView(v, new FrameLayout.LayoutParams(-1, -1));
    }

    void closeTab(int id) {
        WebView v = tabs.get(id);
        if (v == null) return;
        tabs.remove(id);
        holder.removeView(v);
        v.destroy();
        if (shown == id) shown = -1;
    }

    void showTab(int id) {
        shown = id;
        for (int i = 0; i < tabs.size(); i++) {
            WebView v = tabs.valueAt(i);
            boolean on = tabs.keyAt(i) == id;
            v.setVisibility(on ? View.VISIBLE : View.GONE);
            if (on) v.onResume(); else v.onPause();
        }
    }

    void load(int id, String url) {
        WebView v = tabs.get(id);
        if (v != null) v.loadUrl(url);
    }

    void goBack(int id) {
        WebView v = tabs.get(id);
        if (v != null && v.canGoBack()) v.goBack();
    }

    void goForward(int id) {
        WebView v = tabs.get(id);
        if (v != null && v.canGoForward()) v.goForward();
    }

    void reload(int id) {
        WebView v = tabs.get(id);
        if (v != null) v.reload();
    }

    void stop(int id) {
        WebView v = tabs.get(id);
        if (v != null) v.stopLoading();
    }

    void keyboard(boolean on) {
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (on) {
            overlay.setFocusableInTouchMode(true);
            overlay.requestFocus();
            imm.restartInput(overlay);
            imm.showSoftInput(overlay, 0);
        } else {
            imm.hideSoftInputFromWindow(overlay.getWindowToken(), 0);
            overlay.clearFocus();
        }
    }

    void share(String title, String url) {
        Intent i = new Intent(Intent.ACTION_SEND);
        i.setType("text/plain");
        i.putExtra(Intent.EXTRA_SUBJECT, title);
        i.putExtra(Intent.EXTRA_TEXT, url);
        try {
            startActivity(Intent.createChooser(i, null));
        } catch (ActivityNotFoundException e) {
            // rien à faire
        }
    }

    /** Capture la page à l'écran (sans le calque Rust, qui est une autre surface). */
    void snapshot(int tag, float x, float y, float w, float height, float scale) {
        int bw = Math.max(1, (int) (w * scale)), bh = Math.max(1, (int) (height * scale));
        int slot = tag == 0 ? 0 : tag == 1 ? 1 : 2;
        Bitmap b = snapBufs[slot];
        if (slot == 2 || b == null || b.getWidth() != bw || b.getHeight() != bh) {
            b = Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888);
            if (slot != 2) snapBufs[slot] = b;
        }
        if (!webVisible || fullscreen != null) {
            nSnapshotFailed(h);
            return;
        }
        if (snapBmp != null) {
            // Une capture à la fois (Rust n'en demande pas d'autre avant la réponse).
            nSnapshotFailed(h);
            return;
        }
        snapBmp = b;
        snapTag = tag;
        snapX = x;
        snapY = y;
        snapW = w;
        snapH = height;
        Rect r = new Rect((int) x, (int) y, (int) (x + w), (int) (y + height));
        try {
            PixelCopy.request(getWindow(), r, b, this, ui);
        } catch (IllegalArgumentException e) {
            snapBmp = null;
            nSnapshotFailed(h);
        }
    }

    @Override
    public void onPixelCopyFinished(int res) {
        Bitmap b = snapBmp;
        snapBmp = null;
        if (h == 0 || b == null) return;
        if (res == PixelCopy.SUCCESS) nSnapshot(h, snapTag, b, snapX, snapY, snapW, snapH);
        else nSnapshotFailed(h);
        kick();
    }

    void webVisible(boolean v) {
        webVisible = v;
        holder.setVisibility(v ? View.VISIBLE : View.INVISIBLE);
    }

    void haptic() {
        overlay.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
    }

    void leave() {
        moveTaskToBack(true);
    }

    // --------------------------------------------------------------- web
    @Override
    public void onScrollChange(View view, int x, int y, int ox, int oy) {
        if (h != 0 && y != oy && view.getTag() instanceof Integer) {
            nScroll(h, (Integer) view.getTag(), y - oy);
            kick();
        }
    }

    @Override
    public void onDownloadStart(String url, String agent, String disposition, String mime, long len) {
        download(url, agent, disposition, mime);
    }

    void exitFullscreen() {
        if (fullscreen == null) return;
        root.removeView(fullscreen);
        fullscreen = null;
        overlay.setVisibility(View.VISIBLE);
        if (fullscreenDone != null) fullscreenDone.onCustomViewHidden();
        fullscreenDone = null;
        kick();
    }

    private void download(String url, String agent, String disposition, String mime) {
        try {
            String name = URLUtil.guessFileName(url, disposition, mime);
            DownloadManager.Request r = new DownloadManager.Request(Uri.parse(url));
            r.setMimeType(mime);
            String cookies = CookieManager.getInstance().getCookie(url);
            if (cookies != null) r.addRequestHeader("Cookie", cookies);
            r.addRequestHeader("User-Agent", agent);
            r.setTitle(name);
            r.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
            r.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name);
            ((DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE)).enqueue(r);
        } catch (Exception e) {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (Exception ignored) {
            }
        }
    }

}
