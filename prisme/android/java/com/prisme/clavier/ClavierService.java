package com.prisme.clavier;

import android.content.Context;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.Surface;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * Pont minimal entre Android et Prisme Clavier, écrit en Rust (libprisme.so).
 *
 * Android impose qu'un clavier soit un InputMethodService Java : cette classe ne fait
 * que transmettre surface, touchers et champ de saisie au code Rust (src/clavier/), et
 * exposer quelques méthodes que Rust rappelle pour insérer le texte. Toute la logique
 * et tout le dessin (OpenGL ES 3, verre liquide) sont en Rust.
 */
public final class ClavierService extends InputMethodService {
    static {
        System.loadLibrary("prisme");
    }

    long h;
    private ClavierVue view;

    // ----------------------------------------------------------- vers Rust
    private native long nCreate(String dir, float density);
    private native void nDestroy(long h);
    native void nSurface(long h, Surface s);
    native void nSize(long h, int w, int height, int bottom);
    native int nHeight(long h);
    native boolean nFrame(long h);
    native void nTouch(long h, int action, int id, float x, float y);
    private native void nStart(long h, int inputType, int imeOptions, String actionLabel);
    private native void nRefresh(long h);

    @Override
    public void onCreate() {
        super.onCreate();
        h = nCreate(getFilesDir().getAbsolutePath(), getResources().getDisplayMetrics().density);
    }

    @Override
    public void onDestroy() {
        if (h != 0) nDestroy(h);
        h = 0;
        super.onDestroy();
    }

    @Override
    public View onCreateInputView() {
        transparentWindow();
        view = new ClavierVue(this);
        return view;
    }

    /** Fenêtre du clavier sans fond, barre de navigation comprise. */
    private void transparentWindow() {
        if (getWindow() == null) return;
        android.view.Window w = getWindow().getWindow();
        if (w == null) return;
        w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT));
        w.addFlags(android.view.WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
        w.setNavigationBarColor(android.graphics.Color.TRANSPARENT);
        if (android.os.Build.VERSION.SDK_INT >= 29) w.setNavigationBarContrastEnforced(false);
    }

    @Override
    public boolean onEvaluateFullscreenMode() {
        return false;
    }

    @Override
    public void onStartInputView(EditorInfo ei, boolean restarting) {
        super.onStartInputView(ei, restarting);
        String label = ei.actionLabel != null ? ei.actionLabel.toString() : null;
        nStart(h, ei.inputType, ei.imeOptions, label);
        kick();
    }

    @Override
    public void onUpdateSelection(int os, int oe, int ns, int ne, int cs, int ce) {
        super.onUpdateSelection(os, oe, ns, ne, cs, ce);
        nRefresh(h);
        kick();
    }

    // ----------------------------------------------------------- rappelé par Rust
    public void commit(String t) {
        InputConnection ic = getCurrentInputConnection();
        if (ic != null) ic.commitText(t, 1);
    }

    public void deleteBefore(int n) {
        InputConnection ic = getCurrentInputConnection();
        if (ic != null) ic.deleteSurroundingText(n, 0);
    }

    public void key(int code) {
        sendDownUpKeyEvents(code);
    }

    public void editorAction() {
        EditorInfo ei = getCurrentInputEditorInfo();
        InputConnection ic = getCurrentInputConnection();
        if (ic == null || ei == null) return;
        int action = ei.imeOptions & EditorInfo.IME_MASK_ACTION;
        boolean noAction = (ei.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) != 0
                || action == EditorInfo.IME_ACTION_NONE || action == EditorInfo.IME_ACTION_UNSPECIFIED;
        if (noAction) {
            sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER);
        } else {
            ic.performEditorAction(action);
        }
    }

    public String before(int n) {
        InputConnection ic = getCurrentInputConnection();
        if (ic == null) return "";
        CharSequence c = ic.getTextBeforeCursor(n, 0);
        return c == null ? "" : c.toString();
    }

    public boolean caps() {
        InputConnection ic = getCurrentInputConnection();
        EditorInfo ei = getCurrentInputEditorInfo();
        if (ic == null || ei == null || ei.inputType == 0) return false;
        return ic.getCursorCapsMode(ei.inputType) != 0;
    }

    public void haptic() {
        if (view != null) view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
    }

    @SuppressWarnings("deprecation")
    public void nextIme() {
        if (Build.VERSION.SDK_INT >= 28) {
            if (!switchToNextInputMethod(false)) imePicker();
        } else {
            InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
            if (getWindow() != null && getWindow().getWindow() != null) {
                imm.switchToNextInputMethod(getWindow().getWindow().getAttributes().token, false);
            }
        }
    }

    public void imePicker() {
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        imm.showInputMethodPicker();
    }

    public void kick() {
        if (view != null) view.kick();
    }
}
