package com.nega.app;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.text.InputType;
import android.util.Base64;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.DownloadListener;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.SslErrorHandler;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONObject;

import java.security.MessageDigest;
import java.util.Locale;

/**
 * Nega para Android: una sola ventana que carga la web que sirve el PC.
 *
 * - El PC da la cara (HTML, CSS, JS): cualquier cambio de la web llega solo.
 * - El certificado del PC es de casa (sin autoridad pública). Se acepta la primera vez
 *   y se recuerda su huella; si cambia, se avisa y no se sigue.
 * - La vinculación se guarda en la propia web (localStorage) y el enlace del QR la mete sola.
 */
public class MainActivity extends Activity {

    private static final int FILE_CHOOSER = 4101;
    private static final int PERMISSIONS = 4102;

    private WebView web;
    private SharedPreferences prefs;
    private ValueCallback<Uri[]> fileCallback;
    private String baseUrl = "";
    private boolean updateShown = false;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        prefs = getSharedPreferences("nega", MODE_PRIVATE);
        getWindow().setStatusBarColor(Color.parseColor("#0B0D10"));
        getWindow().setNavigationBarColor(Color.parseColor("#0B0D10"));
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        String fromLink = handleLink(getIntent());
        String lastUrl = prefs.getString("url", "");
        if (fromLink != null) openApp(fromLink);
        else if (lastUrl.length() > 0) openApp(lastUrl);
        else setupScreen();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        String fromLink = handleLink(intent);
        if (fromLink != null) openApp(fromLink);
    }

    /** Lee nega://open?u=...&t=... y devuelve la dirección con el código dentro. */
    private String handleLink(Intent intent) {
        if (intent == null || intent.getData() == null) return null;
        Uri d = intent.getData();
        if (!"nega".equals(d.getScheme())) return null;
        String u = d.getQueryParameter("u");
        if (u == null || u.length() == 0) return null;
        String t = d.getQueryParameter("t");
        String url = normalize(u);
        prefs.edit().putString("url", url).apply();
        return t != null && t.length() >= 4 ? url + "#pair=" + t : url;
    }

    private String normalize(String raw) {
        String u = raw.trim();
        if (!u.startsWith("http://") && !u.startsWith("https://")) {
            u = "https://" + u;
            if (!u.matches("^https://[^/:]+:\\d+.*$")) u = u.replaceFirst("^(https://[^/]+)", "$1:8766");
            if (!u.endsWith("/")) u = u + "/";
        }
        return u;
    }

    // ------------------------------------------------------------ primera vez
    private void setupScreen() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setBackgroundColor(Color.parseColor("#0B0D10"));
        int pad = (int) (28 * getResources().getDisplayMetrics().density);
        box.setPadding(pad, pad, pad, pad);

        TextView title = new TextView(this);
        title.setText("Nega");
        title.setTextColor(Color.WHITE);
        title.setTextSize(34);
        title.setGravity(Gravity.CENTER);
        box.addView(title);

        TextView help = new TextView(this);
        help.setText("Escribe la dirección de tu PC. La ves en el panel de Nega o en el QR.\n\nEjemplo: 192.168.0.62");
        help.setTextColor(Color.parseColor("#A7AFB9"));
        help.setTextSize(15);
        help.setGravity(Gravity.CENTER);
        help.setPadding(0, pad / 2, 0, pad / 2);
        box.addView(help);

        EditText field = new EditText(this);
        field.setHint("192.168.0.62");
        field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        field.setTextColor(Color.WHITE);
        field.setHintTextColor(Color.parseColor("#6B7280"));
        box.addView(field, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        Button go = new Button(this);
        go.setText("Abrir Nega");
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, (int) (56 * getResources().getDisplayMetrics().density));
        lp.topMargin = pad / 2;
        box.addView(go, lp);

        go.setOnClickListener(v -> {
            String raw = field.getText().toString().trim();
            if (raw.length() < 4) { Toast.makeText(this, "Escribe la dirección del PC", Toast.LENGTH_SHORT).show(); return; }
            String url = normalize(raw);
            prefs.edit().putString("url", url).apply();
            openApp(url);
        });

        setContentView(box);
    }

    // ------------------------------------------------------------ la app
    private void openApp(String url) {
        if (url == null || url.length() == 0) return;
        baseUrl = url.split("#")[0];
        prefs.edit().putString("url", baseUrl).apply();

        web = new WebView(this);
        web.setBackgroundColor(Color.parseColor("#0B0D10"));
        web.setLayoutParams(new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(true);
        s.setLoadWithOverviewMode(false);
        s.setUseWideViewPort(true);
        s.setTextZoom(100);
        if (Build.VERSION.SDK_INT >= 26) s.setSafeBrowsingEnabled(false);
        CookieManager.getInstance().setAcceptCookie(true);

        web.addJavascriptInterface(new Bridge(), "NegaApp");
        web.setWebViewClient(new Client());
        web.setWebChromeClient(new Chrome());
        web.setDownloadListener(new Downloader());

        setContentView(web);
        web.loadUrl(appUrl(url));
        askPermissions();
    }

    /** Marca la carga como app: la web no enseña la pantalla de «añadir a inicio». */
    private String appUrl(String url) {
        int hash = url.indexOf('#');
        String base = hash >= 0 ? url.substring(0, hash) : url;
        String frag = hash >= 0 ? url.substring(hash) : "";
        base += (base.contains("?") ? "&" : "?") + "app=1";
        return base + frag;
    }

    private void askPermissions() {
        if (Build.VERSION.SDK_INT >= 23) {
            requestPermissions(new String[] {
                    Manifest.permission.CAMERA,
                    Manifest.permission.RECORD_AUDIO,
                    Manifest.permission.POST_NOTIFICATIONS
            }, PERMISSIONS);
        }
    }

    private final class Client extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            Uri u = r.getUrl();
            if (u == null) return false;
            String sch = u.getScheme();
            if ("nega".equals(sch)) { openApp(handleLink(new Intent(Intent.ACTION_VIEW, u))); return true; }
            /* Dentro de la app solo se queda lo seguro del PC. La página de descarga va por
               HTTP (sin aviso de certificado): se abre en el navegador del móvil. */
            if ("https".equals(sch) && u.getHost() != null && baseUrl.contains(u.getHost())) return false;
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, u));
            } catch (Exception ignored) { }
            return true;
        }

        /** Acepta el certificado de casa la primera vez y recuerda su huella por PC. */
        @Override
        public void onReceivedSslError(WebView v, SslErrorHandler handler, android.net.http.SslError err) {
            try {
                String host = err.getUrl() == null ? "pc" : Uri.parse(err.getUrl()).getHost();
                Bundle st = android.net.http.SslCertificate.saveState(err.getCertificate());
                byte[] der = st == null ? null : st.getByteArray("x509-certificate");
                String digest = der != null ? sha256(der) : sha256(String.valueOf(err.getCertificate()));
                String key = "cert." + host;
                String known = prefs.getString(key, "");
                if (known.length() == 0) {
                    prefs.edit().putString(key, digest).apply();
                    handler.proceed();
                    Toast.makeText(MainActivity.this, "Certificado de tu PC guardado", Toast.LENGTH_SHORT).show();
                    return;
                }
                if (known.equals(digest)) { handler.proceed(); return; }
                handler.cancel();
                new AlertDialog.Builder(MainActivity.this)
                        .setTitle("Certificado distinto")
                        .setMessage("El certificado de " + host + " cambió. Si reinstalaste Nega en el PC, borra los datos de la app y vuelve a vincularla.")
                        .setPositiveButton("Entendido", null)
                        .show();
            } catch (Exception e) {
                handler.cancel();
            }
        }

        @Override
        public void onPageFinished(WebView v, String url) {
            if (url.startsWith("https")) v.evaluateJavascript(CHECK_UPDATE, null);
        }
    }

    private final class Chrome extends WebChromeClient {
        @Override
        public void onPermissionRequest(final PermissionRequest request) {
            runOnUiThread(() -> {
                try { request.grant(request.getResources()); } catch (Exception ignored) { }
            });
        }

        @Override
        public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> cb, FileChooserParams params) {
            if (fileCallback != null) fileCallback.onReceiveValue(null);
            fileCallback = cb;
            try {
                Intent i = new Intent(Intent.ACTION_GET_CONTENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("*/*");
                startActivityForResult(Intent.createChooser(i, "Elegir archivo"), FILE_CHOOSER);
                return true;
            } catch (Exception e) {
                fileCallback = null;
                return false;
            }
        }

        @Override
        public void onProgressChanged(WebView v, int p) { }
    }

    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        if (req == FILE_CHOOSER) {
            if (fileCallback == null) return;
            Uri[] out = null;
            if (res == RESULT_OK && data != null) {
                if (data.getClipData() != null) {
                    int n = data.getClipData().getItemCount();
                    out = new Uri[n];
                    for (int i = 0; i < n; i++) out[i] = data.getClipData().getItemAt(i).getUri();
                } else if (data.getData() != null) {
                    out = new Uri[] { data.getData() };
                }
            }
            fileCallback.onReceiveValue(out);
            fileCallback = null;
            return;
        }
        super.onActivityResult(req, res, data);
    }

    /** Descargas de la web (Estante, Recibidos, archivos): las baja el móvil de verdad. */
    private final class Downloader implements DownloadListener {
        @Override
        public void onDownloadStart(String url, String ua, String cd, String mime, long len) {
            try {
                DownloadManager.Request r = new DownloadManager.Request(Uri.parse(url));
                String name = android.webkit.URLUtil.guessFileName(url, cd, mime);
                r.setMimeType(mime);
                r.addRequestHeader("Cookie", CookieManager.getInstance().getCookie(url));
                r.setTitle(name);
                r.setDescription("Nega");
                r.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
                r.setDestinationInExternalFilesDir(MainActivity.this, Environment.DIRECTORY_DOWNLOADS, name);
                DownloadManager dm = (DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE);
                dm.enqueue(r);
                Toast.makeText(MainActivity.this, "Descargando " + name, Toast.LENGTH_SHORT).show();
            } catch (Exception e) {
                try { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url))); } catch (Exception ignored) { }
            }
        }
    }

    // ------------------------------------------------------------ actualización
    private static final String CHECK_UPDATE =
            "(function(){try{fetch('/api/android/latest',{cache:'no-store'})" +
            ".then(function(r){return r.json()})" +
            ".then(function(j){if(window.NegaApp&&j&&j.versionCode)NegaApp.updateInfo(JSON.stringify(j))})" +
            ".catch(function(){})}catch(e){}})();";

    private final class Bridge {
        @JavascriptInterface
        public void updateInfo(final String json) {
            runOnUiThread(() -> {
                if (updateShown || json == null) return;
                try {
                    JSONObject j = new JSONObject(json);
                    int remote = j.optInt("versionCode", 0);
                    int mine = mineVersionCode();
                    if (remote <= mine) return;
                    updateShown = true;
                    String apk = j.optString("apk", "/android/Nega-Android.apk");
                    String url = apk.startsWith("http") ? apk : baseUrl.replaceAll("/+$", "") + apk;
                    new AlertDialog.Builder(MainActivity.this)
                            .setTitle("Nueva versión de Nega")
                            .setMessage("Hay una versión nueva de la app (" + j.optString("versionName", "") + "). Se descarga y la instalas con dos toques.")
                            .setPositiveButton("Actualizar", (d, w) -> downloadApk(url))
                            .setNegativeButton("Ahora no", null)
                            .show();
                } catch (Exception ignored) { }
            });
        }
    }

    private int mineVersionCode() {
        try { return getPackageManager().getPackageInfo(getPackageName(), 0).versionCode; }
        catch (Exception e) { return 0; }
    }

    private void downloadApk(String url) {
        try {
            DownloadManager.Request r = new DownloadManager.Request(Uri.parse(url));
            r.setMimeType("application/vnd.android.package-archive");
            r.setTitle("Nega para Android");
            r.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
            r.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, "Nega-Android.apk");
            ((DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE)).enqueue(r);
            Toast.makeText(this, "Descargando la app. Toca el aviso al terminar para instalarla.", Toast.LENGTH_LONG).show();
        } catch (Exception e) {
            try { startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url))); } catch (Exception ignored) { }
        }
    }

    // ------------------------------------------------------------ sistema
    @Override
    public void onRequestPermissionsResult(int req, String[] perms, int[] res) {
        if (req == PERMISSIONS) {
            for (int i = 0; i < perms.length && i < res.length; i++) {
                if (res[i] != PackageManager.PERMISSION_GRANTED
                        && (Manifest.permission.CAMERA.equals(perms[i]) || Manifest.permission.RECORD_AUDIO.equals(perms[i]))) {
                    Toast.makeText(this, "Sin cámara ni micro, esa pestaña no funcionará", Toast.LENGTH_LONG).show();
                }
            }
        }
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) web.goBack();
        else moveTaskToBack(true);
    }

    @Override
    protected void onPause() {
        super.onPause();
        if (web != null) web.onPause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (web != null) web.onResume();
    }

    @Override
    protected void onDestroy() {
        if (web != null) {
            web.removeJavascriptInterface("NegaApp");
            web.destroy();
            web = null;
        }
        super.onDestroy();
    }

    private static String sha256(String s) throws Exception {
        return sha256(s.getBytes("UTF-8"));
    }

    private static String sha256(byte[] raw) throws Exception {
        MessageDigest md = MessageDigest.getInstance("SHA-256");
        byte[] d = md.digest(raw);
        StringBuilder sb = new StringBuilder();
        for (byte b : d) sb.append(String.format(Locale.US, "%02x", b));
        return sb.toString();
    }
}
