package fr.plume.launcher;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.AlertDialog;
import android.app.NotificationManager;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.GestureDetector;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.BaseAdapter;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import java.text.Collator;
import java.text.Normalizer;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Plume : launcher minimaliste.
 * Une seule activité, aucune dépendance, aucun service en arrière-plan,
 * aucune icône chargée en mémoire (tout est en texte).
 */
public final class HomeActivity extends Activity {

    private static final int MODE_APPS = 0, MODE_GAMES = 1;
    private static final int MAX_FAVS = 7;

    /** Une appli lançable. */
    static final class App {
        final String label, pkg, cls, search;
        final boolean gameByCategory;
        App(String label, String pkg, String cls, boolean game) {
            this.label = label; this.pkg = pkg; this.cls = cls; this.gameByCategory = game;
            this.search = fold(label);
        }
        String key() { return pkg + "/" + cls; }
    }

    private final Handler ui = new Handler(Looper.getMainLooper());
    private final List<App> apps = new ArrayList<>();
    private final List<App> shown = new ArrayList<>();
    private SharedPreferences prefs;

    private View home, drawer;
    private LinearLayout favsBox;
    private TextView stats, drawerTitle, drawerSub;
    private ProgressBar ramBar;
    private EditText search;
    private ListView list;
    private final Adapter adapter = new Adapter();
    private int mode = MODE_APPS;
    private GestureDetector gestures;

    private final BroadcastReceiver packagesChanged = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) { loadApps(); }
    };

    // ------------------------------------------------------------------ cycle de vie

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.home);
        prefs = getSharedPreferences("plume", MODE_PRIVATE);

        home = findViewById(R.id.home);
        drawer = findViewById(R.id.drawer);
        favsBox = findViewById(R.id.favs);
        stats = findViewById(R.id.stats);
        ramBar = findViewById(R.id.ramBar);
        drawerTitle = findViewById(R.id.drawerTitle);
        drawerSub = findViewById(R.id.drawerSub);
        search = findViewById(R.id.search);
        list = findViewById(R.id.list);
        list.setAdapter(adapter);

        list.setOnItemClickListener((p, v, pos, id) -> open(shown.get(pos)));
        list.setOnItemLongClickListener((p, v, pos, id) -> { menu(shown.get(pos)); return true; });

        findViewById(R.id.btnEco).setOnClickListener(v -> openBatterySaver());
        findViewById(R.id.btnBoost).setOnClickListener(v -> boost(null));
        findViewById(R.id.btnGame).setOnClickListener(v -> showDrawer(MODE_GAMES));
        findViewById(R.id.hint).setOnClickListener(v -> showDrawer(MODE_APPS));
        stats.setOnClickListener(v -> refreshStats());

        drawerSub.setOnClickListener(v -> {
            if (mode != MODE_GAMES) return;
            boolean on = !prefs.getBoolean("dnd", true);
            prefs.edit().putBoolean("dnd", on).apply();
            if (on && !dndAllowed()) askDndAccess();
            updateDrawerHeader();
        });

        search.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int a, int b, int c) {}
            public void onTextChanged(CharSequence s, int a, int b, int c) {}
            public void afterTextChanged(Editable e) { filter(); }
        });
        search.setOnEditorActionListener((v, action, ev) -> {
            if (action == EditorInfo.IME_ACTION_GO && !shown.isEmpty()) { open(shown.get(0)); return true; }
            return false;
        });

        gestures = new GestureDetector(this, new GestureDetector.SimpleOnGestureListener() {
            @Override public boolean onFling(MotionEvent a, MotionEvent b, float vx, float vy) {
                if (a == null || Math.abs(vy) < Math.abs(vx) * 1.5f || Math.abs(vy) < 900) return false;
                if (drawer.getVisibility() != View.VISIBLE && vy < 0) { showDrawer(MODE_APPS); return true; }
                if (drawer.getVisibility() == View.VISIBLE && vy > 0 && !list.canScrollVertically(-1)
                        && b.getY() - a.getY() > dp(80)) { hideDrawer(); return true; }
                return false;
            }
        });

        IntentFilter f = new IntentFilter();
        f.addAction(Intent.ACTION_PACKAGE_ADDED);
        f.addAction(Intent.ACTION_PACKAGE_REMOVED);
        f.addAction(Intent.ACTION_PACKAGE_CHANGED);
        f.addDataScheme("package");
        registerReceiver(packagesChanged, f);

        loadApps();
    }

    @Override
    protected void onResume() {
        super.onResume();
        restoreDnd();
        refreshStats();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        hideDrawer(); // bouton Accueil : on revient toujours à l'écran principal
    }

    @Override
    protected void onDestroy() {
        unregisterReceiver(packagesChanged);
        super.onDestroy();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (drawer.getVisibility() == View.VISIBLE) hideDrawer();
        // sur l'accueil, Retour ne fait rien (comportement normal d'un launcher)
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent ev) {
        gestures.onTouchEvent(ev);
        return super.dispatchTouchEvent(ev);
    }

    // ------------------------------------------------------------------ applis

    private void loadApps() {
        new Thread(() -> {
            PackageManager pm = getPackageManager();
            Intent main = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER);
            List<ResolveInfo> found = pm.queryIntentActivities(main, 0);
            List<App> out = new ArrayList<>(found.size());
            for (ResolveInfo r : found) {
                if (r.activityInfo == null || getPackageName().equals(r.activityInfo.packageName)) continue;
                ApplicationInfo ai = r.activityInfo.applicationInfo;
                out.add(new App(String.valueOf(r.loadLabel(pm)), r.activityInfo.packageName,
                        r.activityInfo.name, isGameCategory(ai)));
            }
            Collator col = Collator.getInstance(Locale.getDefault());
            col.setStrength(Collator.PRIMARY);
            Collections.sort(out, (x, y) -> col.compare(x.label, y.label));
            ui.post(() -> {
                apps.clear();
                apps.addAll(out);
                renderFavs();
                filter();
            });
        }, "plume-load").start();
    }

    @SuppressWarnings("deprecation")
    private static boolean isGameCategory(ApplicationInfo ai) {
        if (ai == null) return false;
        if (Build.VERSION.SDK_INT >= 26 && ai.category == ApplicationInfo.CATEGORY_GAME) return true;
        return (ai.flags & ApplicationInfo.FLAG_IS_GAME) != 0;
    }

    private boolean isGame(App a) {
        if (prefs.getStringSet("games_del", Collections.emptySet()).contains(a.pkg)) return false;
        return a.gameByCategory || prefs.getStringSet("games_add", Collections.emptySet()).contains(a.pkg);
    }

    private void filter() {
        String q = fold(search.getText().toString().trim());
        shown.clear();
        for (App a : apps) {
            if (mode == MODE_GAMES && !isGame(a)) continue;
            if (q.isEmpty() || a.search.contains(q)) shown.add(a);
        }
        adapter.notifyDataSetChanged();
        if (mode == MODE_GAMES) updateDrawerHeader();
    }

    private void open(App a) {
        if (mode == MODE_GAMES && drawer.getVisibility() == View.VISIBLE) { launchGame(a); return; }
        start(a);
    }

    private void start(App a) {
        Intent i = new Intent(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .setComponent(new ComponentName(a.pkg, a.cls))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
        try {
            startActivity(i);
        } catch (Exception e) {
            toast("Impossible d'ouvrir " + a.label);
        }
    }

    // ------------------------------------------------------------------ tiroir

    private void showDrawer(int m) {
        mode = m;
        search.setText("");
        drawerTitle.setText(m == MODE_GAMES ? "Mode jeu" : "Applis");
        updateDrawerHeader();
        filter();
        list.setSelection(0);
        drawer.setAlpha(0f);
        drawer.setTranslationY(dp(40));
        drawer.setVisibility(View.VISIBLE);
        drawer.animate().alpha(1f).translationY(0).setDuration(160).start();
        home.setVisibility(View.INVISIBLE);
        if (m == MODE_APPS) {
            search.requestFocus();
            ui.postDelayed(() -> imm().showSoftInput(search, InputMethodManager.SHOW_IMPLICIT), 120);
        }
    }

    private void hideDrawer() {
        if (drawer.getVisibility() != View.VISIBLE) return;
        imm().hideSoftInputFromWindow(search.getWindowToken(), 0);
        search.clearFocus();
        drawer.setVisibility(View.GONE);
        home.setVisibility(View.VISIBLE);
        mode = MODE_APPS;
        refreshStats();
    }

    private void updateDrawerHeader() {
        if (mode == MODE_GAMES) {
            boolean dnd = prefs.getBoolean("dnd", true);
            drawerSub.setText(shown.size() + " jeu(x) · lancement avec Boost"
                    + "\nNe pas déranger pendant le jeu : " + (dnd ? "OUI" : "NON") + "  (toucher pour changer)"
                    + "\nAppui long sur une appli dans « Applis » pour l'ajouter ici");
        } else {
            drawerSub.setText(apps.size() + " applis · appui long pour les options");
        }
    }

    private InputMethodManager imm() {
        return (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
    }

    // ------------------------------------------------------------------ favoris

    private List<String> favKeys() {
        String raw = prefs.getString("favs", "");
        List<String> out = new ArrayList<>();
        for (String s : raw.split("\n")) if (!s.isEmpty()) out.add(s);
        return out;
    }

    private void saveFavs(List<String> keys) {
        prefs.edit().putString("favs", android.text.TextUtils.join("\n", keys)).apply();
        renderFavs();
    }

    private App find(String key) {
        for (App a : apps) if (a.key().equals(key)) return a;
        return null;
    }

    private void renderFavs() {
        favsBox.removeAllViews();
        List<String> keys = favKeys();
        int n = 0;
        for (String k : keys) {
            App a = find(k);
            if (a == null) continue;
            TextView t = new TextView(this);
            t.setText(a.label);
            t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 26);
            t.setTypeface(Typeface.create("sans-serif-light", Typeface.NORMAL));
            t.setTextColor(getColor(R.color.fg));
            t.setPadding(0, dp(9), dp(24), dp(9));
            t.setSingleLine(true);
            t.setOnClickListener(v -> start(a));
            t.setOnLongClickListener(v -> { menu(a); return true; });
            favsBox.addView(t, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT));
            n++;
        }
        if (n == 0) {
            TextView t = new TextView(this);
            t.setText("Glisse vers le haut, puis appui long sur une appli\npour l'épingler ici.");
            t.setTextColor(getColor(R.color.dim));
            t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14);
            t.setLineSpacing(0, 1.3f);
            favsBox.addView(t);
        }
    }

    // ------------------------------------------------------------------ menu appli

    private void menu(App a) {
        List<String> keys = favKeys();
        boolean fav = keys.contains(a.key());
        boolean game = isGame(a);
        String[] items = {
                fav ? "Retirer de l'accueil" : "Épingler sur l'accueil",
                game ? "Retirer du mode jeu" : "Ajouter au mode jeu",
                "Lancer avec Boost",
                "Infos de l'appli",
                "Désinstaller"
        };
        new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle(a.label)
                .setItems(items, (d, which) -> {
                    switch (which) {
                        case 0:
                            if (fav) keys.remove(a.key());
                            else if (keys.size() >= MAX_FAVS) { toast("Maximum " + MAX_FAVS + " favoris"); return; }
                            else keys.add(a.key());
                            saveFavs(keys);
                            break;
                        case 1: toggleGame(a, !game); break;
                        case 2: launchGame(a); break;
                        case 3:
                            startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                    Uri.parse("package:" + a.pkg)));
                            break;
                        case 4:
                            startActivity(new Intent(Intent.ACTION_DELETE, Uri.parse("package:" + a.pkg)));
                            break;
                    }
                })
                .show();
    }

    private void toggleGame(App a, boolean on) {
        Set<String> add = new HashSet<>(prefs.getStringSet("games_add", Collections.emptySet()));
        Set<String> del = new HashSet<>(prefs.getStringSet("games_del", Collections.emptySet()));
        if (on) { del.remove(a.pkg); if (!a.gameByCategory) add.add(a.pkg); }
        else { add.remove(a.pkg); if (a.gameByCategory) del.add(a.pkg); }
        prefs.edit().putStringSet("games_add", add).putStringSet("games_del", del).apply();
        filter();
    }

    // ------------------------------------------------------------------ stats

    private void refreshStats() {
        ActivityManager.MemoryInfo mi = memInfo();
        Intent bat = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        String batTxt = "";
        if (bat != null) {
            int level = bat.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
            int scale = bat.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
            int plugged = bat.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0);
            if (level >= 0) batTxt = "BATTERIE " + (level * 100 / scale) + "%" + (plugged != 0 ? " ⚡" : "") + "   ·   ";
        }
        long freeMb = mi.availMem >> 20, totalMb = mi.totalMem >> 20;
        stats.setText(batTxt + "RAM LIBRE " + gb(freeMb) + " / " + gb(totalMb));
        ramBar.setProgress(totalMb == 0 ? 0 : (int) ((totalMb - freeMb) * 100 / totalMb));
    }

    private ActivityManager.MemoryInfo memInfo() {
        ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
        ((ActivityManager) getSystemService(ACTIVITY_SERVICE)).getMemoryInfo(mi);
        return mi;
    }

    private static String gb(long mb) {
        return String.format(Locale.FRANCE, "%.1f Go", mb / 1024f);
    }

    // ------------------------------------------------------------------ Boost & mode jeu

    /**
     * Ferme les processus en arrière-plan de toutes les applis (sauf {@code keepPkg}).
     * Jusqu'à Android 13 cela libère réellement de la RAM. Depuis Android 14, le système
     * n'autorise une appli qu'à fermer ses propres processus : la RAM est alors gérée
     * entièrement par Android.
     */
    private void boost(Runnable then) {
        final long before = memInfo().availMem;
        stats.setText("BOOST EN COURS…");
        new Thread(() -> {
            ActivityManager am = (ActivityManager) getSystemService(ACTIVITY_SERVICE);
            Set<String> done = new HashSet<>();
            for (App a : new ArrayList<>(apps)) {
                if (then != null && a.pkg.equals(pendingGame)) continue;
                if (done.add(a.pkg)) {
                    try { am.killBackgroundProcesses(a.pkg); } catch (Exception ignored) {}
                }
            }
            try { Thread.sleep(500); } catch (InterruptedException ignored) {}
            long freed = Math.max(0, memInfo().availMem - before) >> 20;
            ui.post(() -> {
                refreshStats();
                if (Build.VERSION.SDK_INT >= 34) {
                    toast(freed > 0 ? "Boost : " + freed + " Mo libérés"
                            : "Boost terminé · Android 14+ gère lui-même la RAM des autres applis");
                } else {
                    toast("Boost : " + freed + " Mo libérés · " + done.size() + " applis nettoyées");
                }
                if (then != null) then.run();
            });
        }, "plume-boost").start();
    }

    private String pendingGame;

    private void launchGame(App game) {
        pendingGame = game.pkg;
        boost(() -> {
            if (prefs.getBoolean("dnd", true)) enableDnd();
            start(game);
            pendingGame = null;
        });
    }

    private NotificationManager nm() {
        return (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
    }

    private boolean dndAllowed() {
        return nm().isNotificationPolicyAccessGranted();
    }

    private void askDndAccess() {
        toast("Autorise Plume pour activer « Ne pas déranger » en jeu");
        try { startActivity(new Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS)); }
        catch (Exception ignored) {}
    }

    private void enableDnd() {
        if (!dndAllowed()) return;
        int current = nm().getCurrentInterruptionFilter();
        if (current != NotificationManager.INTERRUPTION_FILTER_ALL) return; // déjà en mode silencieux : on n'y touche pas
        prefs.edit().putInt("dnd_restore", current).apply();
        nm().setInterruptionFilter(NotificationManager.INTERRUPTION_FILTER_PRIORITY);
    }

    /** Au retour sur l'accueil après une partie, on rétablit les notifications. */
    private void restoreDnd() {
        int prev = prefs.getInt("dnd_restore", -1);
        if (prev == -1) return;
        prefs.edit().remove("dnd_restore").apply();
        if (dndAllowed()) nm().setInterruptionFilter(prev);
    }

    // ------------------------------------------------------------------ Éco

    private void openBatterySaver() {
        String[] actions = {
                Settings.ACTION_BATTERY_SAVER_SETTINGS,
                Intent.ACTION_POWER_USAGE_SUMMARY,
                Settings.ACTION_SETTINGS
        };
        for (String act : actions) {
            try { startActivity(new Intent(act)); return; } catch (Exception ignored) {}
        }
    }

    // ------------------------------------------------------------------ utilitaires

    private int dp(int v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    private void toast(String s) {
        Toast.makeText(this, s, Toast.LENGTH_SHORT).show();
    }

    /** Minuscules sans accents, pour une recherche tolérante (« reglages » trouve « Réglages »). */
    static String fold(String s) {
        String n = Normalizer.normalize(s.toLowerCase(Locale.ROOT), Normalizer.Form.NFD);
        return n.replaceAll("\\p{M}+", "");
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        // Taper une lettre sur un clavier physique ouvre directement la recherche
        if (drawer.getVisibility() != View.VISIBLE && event.isPrintingKey()) {
            showDrawer(MODE_APPS);
        }
        return super.onKeyDown(keyCode, event);
    }

    /** Lignes du tiroir : de simples TextView recyclées, pas d'inflation XML ni d'icônes. */
    private final class Adapter extends BaseAdapter {
        @Override public int getCount() { return shown.size(); }
        @Override public Object getItem(int p) { return shown.get(p); }
        @Override public long getItemId(int p) { return p; }

        @Override
        public View getView(int pos, View convert, ViewGroup parent) {
            TextView t = (TextView) convert;
            if (t == null) {
                t = new TextView(HomeActivity.this);
                t.setTextSize(TypedValue.COMPLEX_UNIT_SP, 18);
                t.setTypeface(Typeface.create("sans-serif-light", Typeface.NORMAL));
                t.setTextColor(getColor(R.color.fg));
                t.setPadding(dp(8), dp(13), dp(8), dp(13));
                t.setSingleLine(true);
                t.setGravity(Gravity.CENTER_VERTICAL);
            }
            App a = shown.get(pos);
            t.setText(mode == MODE_GAMES ? "▶  " + a.label : a.label);
            return t;
        }
    }
}
