package org.rustreader.app;

import android.app.*;
import android.content.*;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.security.keystore.*;
import android.text.InputType;
import android.util.Base64;
import android.widget.*;
import java.io.*;
import java.security.*;
import java.util.*;
import java.util.function.Consumer;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;
import org.json.*;

final class CloudBrowser {
  static final int TREE = 8723;
  private static final String KEY = "RustReader.Nextcloud";
  private final Activity activity;
  private final SharedPreferences prefs;
  private final Consumer<Uri> open;
  private final ArrayList<String> parents = new ArrayList<>();
  private String address, user, password;
  private volatile int generation;

  CloudBrowser(Activity activity, Consumer<Uri> open) {
    this.activity = activity;
    this.open = open;
    prefs = activity.getSharedPreferences("nextcloud", Context.MODE_PRIVATE);
  }

  private static String encode(byte[] bytes) {
    return Base64.encodeToString(bytes, Base64.NO_WRAP);
  }

  private String credential(String value) throws Exception {
    KeyStore store = KeyStore.getInstance("AndroidKeyStore");
    store.load(null);
    Key key = store.getKey(KEY, null);
    if (key == null && value != null) {
      KeyGenerator gen = KeyGenerator.getInstance("AES", "AndroidKeyStore");
      gen.init(
          new KeyGenParameterSpec.Builder(
                  KEY, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
              .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
              .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
              .build());
      key = gen.generateKey();
    }
    Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
    byte[] account = (address + "\n" + user).getBytes("UTF-8");
    if (value != null) {
      cipher.init(Cipher.ENCRYPT_MODE, key);
      cipher.updateAAD(account);
      return encode(cipher.getIV()) + "." + encode(cipher.doFinal(value.getBytes("UTF-8")));
    }
    String[] parts = prefs.getString("secret", "").split("\\.");
    if (parts.length != 2 || key == null)
      throw new IOException("Enter your Nextcloud app password.");
    cipher.init(
        Cipher.DECRYPT_MODE,
        key,
        new GCMParameterSpec(128, Base64.decode(parts[0], Base64.DEFAULT)));
    cipher.updateAAD(account);
    return new String(cipher.doFinal(Base64.decode(parts[1], Base64.DEFAULT)), "UTF-8");
  }

  private EditText field(LinearLayout form, String hint, String value, boolean secret) {
    TextView label = new TextView(activity);
    label.setText(hint);
    form.addView(label);
    EditText edit = new EditText(activity);
    edit.setSingleLine(true);
    edit.setText(value);
    if (secret)
      edit.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
    form.addView(edit);
    return edit;
  }

  void browse() {
    if (!prefs.contains("secret") || !prefs.contains("tree")) {
      settings();
      return;
    }
    address = prefs.getString("address", "");
    user = prefs.getString("user", "");
    try {
      password = credential(null);
      parents.clear();
      list("");
    } catch (Exception failure) {
      settings();
    }
  }

  private void settings() {
    LinearLayout form = new LinearLayout(activity);
    form.setOrientation(LinearLayout.VERTICAL);
    int pad = (int) (16 * activity.getResources().getDisplayMetrics().density);
    form.setPadding(pad, 0, pad, 0);
    EditText url = field(form, "WebDAV URL", prefs.getString("address", ""), false);
    EditText login = field(form, "Username", prefs.getString("user", ""), false);
    EditText pass = field(form, "App password (leave empty to use saved password)", "", true);
    CheckBox remember = new CheckBox(activity);
    remember.setText("Save password on this device");
    remember.setChecked(prefs.contains("secret"));
    form.addView(remember);
    Button folder = new Button(activity);
    String tree = prefs.getString("tree", "");
    folder.setText(
        tree.isEmpty()
            ? "Choose download folder"
            : "Download to " + DocumentsContract.getTreeDocumentId(Uri.parse(tree)));
    form.addView(folder);
    ScrollView scroll = new ScrollView(activity);
    scroll.addView(form);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Open from Nextcloud")
            .setView(scroll)
            .setNegativeButton("Close", null)
            .setPositiveButton("Connect", null)
            .create();
    folder.setOnClickListener(
        v ->
            activity.startActivityForResult(
                new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                    .addFlags(
                        Intent.FLAG_GRANT_READ_URI_PERMISSION
                            | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                            | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),
                TREE));
    dialog.setOnShowListener(
        d ->
            dialog
                .getButton(-1)
                .setOnClickListener(
                    v -> {
                      try {
                        if (prefs.getString("tree", "").isEmpty())
                          throw new IOException("Choose a device download folder first.");
                        address = url.getText().toString().trim();
                        user = login.getText().toString();
                        password = pass.getText().toString();
                        if (password.isEmpty()) password = credential(null);
                        SharedPreferences.Editor settings =
                            prefs.edit().putString("address", address).putString("user", user);
                        if (remember.isChecked())
                          settings.putString("secret", credential(password));
                        else settings.remove("secret");

                        dialog.dismiss();
                        parents.clear();
                        list("", settings);
                      } catch (Exception e) {
                        error(e);
                      }
                    }));
    dialog.show();
    folderButton = folder;
    dialog.setOnDismissListener(
        d -> {
          if (folderButton == folder) folderButton = null;
        });
  }

  private Button folderButton;

  void destination(Intent data) {
    if (data == null || data.getData() == null) return;
    try {
      Uri uri = data.getData();
      activity
          .getContentResolver()
          .takePersistableUriPermission(
              uri,
              data.getFlags()
                  & (Intent.FLAG_GRANT_READ_URI_PERMISSION
                      | Intent.FLAG_GRANT_WRITE_URI_PERMISSION));
      prefs.edit().putString("tree", uri.toString()).apply();
      if (folderButton != null)
        folderButton.setText("Download to " + DocumentsContract.getTreeDocumentId(uri));
    } catch (Exception e) {
      error(e);
    }
  }

  private void error(Exception e) {
    new AlertDialog.Builder(activity)
        .setTitle("Nextcloud")
        .setMessage(e.getMessage() == null ? e.toString() : e.getMessage())
        .setPositiveButton("Close", null)
        .setNeutralButton("Connection settings", (d, w) -> settings())
        .show();
  }

  private boolean active(int token) {
    return generation == token && !activity.isDestroyed() && !activity.isFinishing();
  }

  void close() {
    generation++;
    password = null;
  }

  private ProgressDialog progress(String label) {
    ProgressDialog p = new ProgressDialog(activity);
    p.setMessage(label);
    p.setCancelable(true);
    p.setButton(-2, "Cancel", (d, w) -> generation++);
    p.setOnCancelListener(d -> generation++);
    p.show();
    return p;
  }

  private void list(String href) {
    list(href, null);
  }

  private void list(String href, SharedPreferences.Editor connectedSettings) {
    final String server = address, login = user, secret = password;
    int token = ++generation;
    ProgressDialog wait = progress("Reading folder…");
    new Thread(
            () -> {
              try {
                JSONObject listing =
                    new JSONObject(Native.cloudFolder(server, login, secret, href));
                JSONArray entries = listing.getJSONArray("entries");
                String path = listing.getString("folder");
                String[] names = new String[entries.length()];
                for (int i = 0; i < names.length; i++) {
                  JSONObject e = entries.getJSONObject(i);
                  names[i] = e.getString("name") + (e.getBoolean("folder") ? "/" : "");
                }
                activity.runOnUiThread(
                    () -> {
                      if (!active(token)) return;
                      wait.dismiss();
                      if (connectedSettings != null) connectedSettings.apply();
                      int i = parents.indexOf(path);
                      if (i < 0) parents.add(path);
                      else while (parents.size() > i + 1) parents.remove(parents.size() - 1);
                      AlertDialog.Builder menu =
                          new AlertDialog.Builder(activity)
                              .setTitle(
                                  "Nextcloud · " + Uri.decode(Uri.parse(path).getLastPathSegment()))
                              .setItems(
                                  names,
                                  (d, index) -> {
                                    JSONObject entry = entries.optJSONObject(index);
                                    if (entry.optBoolean("folder")) list(entry.optString("href"));
                                    else download(entry);
                                  })
                              .setNegativeButton("Close", (d, w) -> close())
                              .setPositiveButton("Connection settings", (d, w) -> settings());
                      menu.setOnCancelListener(d -> close());
                      if (names.length == 0) menu.setMessage("No folders or supported books here.");
                      if (parents.size() > 1)
                        menu.setNeutralButton(
                            "Parent folder", (d, w) -> list(parents.get(parents.size() - 2)));
                      menu.show();
                    });
              } catch (Exception e) {
                activity.runOnUiThread(
                    () -> {
                      if (active(token)) {
                        wait.dismiss();
                        error(e);
                      }
                    });
              }
            },
            "Nextcloud folder")
        .start();
  }

  private void download(JSONObject entry) {
    int token = ++generation;
    ProgressDialog wait = progress("Preparing download…");
    final String server = address, login = user, secret = password;
    final Uri tree = Uri.parse(prefs.getString("tree", ""));
    final String key = "copy/" + tree + "/" + user + "/" + entry.optString("href");
    new Thread(
            () -> {
              File tmp = null;
              Uri created = null;
              try {
                String tag = entry.optString("etag", "");
                JSONObject previous = new JSONObject(prefs.getString(key, "{}"));
                Uri local = null;
                if (!tag.isEmpty() && tag.equals(previous.optString("etag"))) {
                  Uri stored = Uri.parse(previous.getString("uri"));
                  try (InputStream in = activity.getContentResolver().openInputStream(stored)) {
                    if (in != null && previous.getString("digest").equals(digest(in, token)))
                      local = stored;
                  } catch (FileNotFoundException | SecurityException ignored) {
                  }
                }
                if (local == null) {
                  if (!active(token)) return;
                  tmp = File.createTempFile("nextcloud-", ".part", activity.getCacheDir());
                  long[] last = {0};
                  String hash =
                      Native.cloudDownload(
                          server,
                          login,
                          secret,
                          entry.toString(),
                          tmp.getAbsolutePath(),
                          bytes -> {
                            long now = android.os.SystemClock.elapsedRealtime();
                            if (now - last[0] >= 250) {
                              last[0] = now;
                              activity.runOnUiThread(
                                  () -> {
                                    if (active(token))
                                      wait.setMessage("Downloading · " + bytes / 1024 + " KiB");
                                  });
                            }
                            return active(token);
                          });
                  if (!active(token)) return;
                  String name = entry.getString("name");
                  String ext = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
                  String type =
                      ext.equals("pdf")
                          ? "application/pdf"
                          : ext.equals("epub")
                              ? "application/epub+zip"
                              : ext.equals("cbz")
                                  ? "application/vnd.comicbook+zip"
                                  : "application/vnd.comicbook-rar";
                  Uri parent =
                      DocumentsContract.buildDocumentUriUsingTree(
                          tree, DocumentsContract.getTreeDocumentId(tree));
                  created =
                      DocumentsContract.createDocument(
                          activity.getContentResolver(), parent, type, name);
                  if (created == null)
                    throw new IOException("The device folder could not create the file.");
                  try (InputStream in = new FileInputStream(tmp);
                      OutputStream out =
                          activity.getContentResolver().openOutputStream(created, "w")) {
                    if (out == null) throw new IOException("Cannot write the downloaded book.");
                    byte[] buf = new byte[65536];
                    int n;
                    while ((n = in.read(buf)) != -1) {
                      if (!active(token)) throw new IOException("Cancelled");
                      out.write(buf, 0, n);
                    }
                  }
                  local = created;
                  created = null;
                  prefs
                      .edit()
                      .putString(
                          key,
                          new JSONObject()
                              .put("uri", local.toString())
                              .put("etag", tag)
                              .put("digest", hash)
                              .toString())
                      .apply();
                }
                final Uri result = local;
                activity.runOnUiThread(
                    () -> {
                      if (active(token)) {
                        wait.dismiss();
                        open.accept(result);
                      }
                    });
              } catch (Exception e) {
                activity.runOnUiThread(
                    () -> {
                      if (active(token)) {
                        wait.dismiss();
                        error(e);
                      }
                    });
              } finally {
                if (tmp != null) tmp.delete();
                if (created != null)
                  try {
                    DocumentsContract.deleteDocument(activity.getContentResolver(), created);
                  } catch (Exception ignored) {
                  }
              }
            },
            "Nextcloud download")
        .start();
  }

  private String digest(InputStream in, int token) throws Exception {
    MessageDigest md = MessageDigest.getInstance("SHA-256");
    byte[] buf = new byte[65536];
    int n;
    while ((n = in.read(buf)) != -1) {
      if (!active(token)) throw new IOException("Cancelled");
      md.update(buf, 0, n);
    }
    StringBuilder hex = new StringBuilder();
    for (byte b : md.digest()) hex.append(String.format(Locale.ROOT, "%02x", b & 255));
    return hex.toString();
  }
}
