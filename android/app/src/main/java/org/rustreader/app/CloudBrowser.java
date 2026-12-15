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
  static final int EDITED_BOOK = 8724;
  private boolean syncing;
  private JSONObject pendingEntry;
  private static final String KEY = "RustReader.Nextcloud";
  private final Activity activity;
  private final SharedPreferences prefs;
  private final Consumer<Uri> open;
  private final ArrayList<String> parents = new ArrayList<>();
  private String address, user, password;
  private String requestedLink;
  private String resumeGeneration;
  private Uri resumeUri;
  String takeResume(Uri book) {
    if (book==null || !book.equals(resumeUri)) return null;
    resumeUri=null;
    return resumeGeneration;
  }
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
    return credential(value, address, user);
  }

  private String credential(String value, String address, String user) throws Exception {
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
    requestedLink = null;
    start(false);
  }

  void fileLink(String link) {
    requestedLink = link;
    start(false);
  }

  String passage(String file, String revision, String body) throws Exception {
    String address = prefs.getString("address", ""), user = prefs.getString("user", "");
    if (!prefs.contains("secret"))
      throw new IOException("Connect an account using Open from Nextcloud first.");
    return Native.cloudPassage(
        address, user, credential(null, address, user), file, revision, body);
  }

  String notes(String file, String revision, String body) throws Exception {
    String address = prefs.getString("address", ""), user = prefs.getString("user", "");
    if (!prefs.contains("secret"))
      throw new IOException(
          "Connect using Open from Nextcloud and save the app password on this device.");
    return Native.cloudNotes(address, user, credential(null, address, user), file, revision, body);
  }

  void sync() {
    requestedLink = null;
    start(true);
  }

  private void start(boolean syncing) {
    this.syncing = syncing;
    pendingEntry = null;
    if (!prefs.contains("secret") || !prefs.contains("tree")) {
      settings();
      return;
    }
    address = prefs.getString("address", "");
    user = prefs.getString("user", "");
    try {
      password = credential(null);
      parents.clear();
      connect(null);
    } catch (Exception failure) {
      settings();
    }
  }

  private LinearLayout settingsForm() {
    LinearLayout form = new LinearLayout(activity);
    form.setOrientation(LinearLayout.VERTICAL);
    int pad = (int) (16 * activity.getResources().getDisplayMetrics().density);
    form.setPadding(pad, 0, pad, 0);
    return form;
  }

  private void settings() {
    LinearLayout form = settingsForm();
    EditText url =
        field(
            form,
            "WebDAV URL from Nextcloud Files settings",
            address == null ? prefs.getString("address", "") : address,
            false);
    url.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
    TextView feedback = new TextView(activity);
    feedback.setAccessibilityLiveRegion(android.view.View.ACCESSIBILITY_LIVE_REGION_POLITE);
    form.addView(feedback);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Check Nextcloud address")
            .setView(form)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Check connection", null)
            .create();
    dialog.setOnShowListener(
        d ->
            dialog
                .getButton(-1)
                .setOnClickListener(
                    v -> {
                      String server = url.getText().toString().trim();
                      int token = ++generation;
                      feedback.setText("Checking HTTPS connection…");
                      url.setEnabled(false);
                      dialog.getButton(-1).setEnabled(false);
                      new Thread(
                              () -> {
                                String failure = null;
                                try {
                                  Native.cloudCheckAddress(server);
                                } catch (IOException e) {
                                  failure = e.getMessage();
                                  if (failure == null)
                                    failure = "Could not check the HTTPS connection.";
                                }
                                final String message = failure;
                                activity.runOnUiThread(
                                    () -> {
                                      if (!active(token) || !dialog.isShowing()) return;
                                      if (message != null) {
                                        feedback.setText(message);
                                        url.setEnabled(true);
                                        dialog.getButton(-1).setEnabled(true);
                                        return;
                                      }
                                      address = server;
                                      dialog.dismiss();
                                      accountSettings();
                                    });
                              },
                              "Nextcloud connection check")
                          .start();
                    }));
    dialog.show();
  }

  private void accountSettings() {
    LinearLayout form = settingsForm();
    TextView server = new TextView(activity);
    server.setText(address);
    form.addView(server);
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
            .setTitle(syncing ? "Upload edited book to Nextcloud" : "Open from Nextcloud")
            .setView(scroll)
            .setNegativeButton("Close", null)
            .setNeutralButton("Change address", (d, w) -> settings())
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
                        connect(settings);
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
    requestedLink = null;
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

  private void connect(SharedPreferences.Editor settings) {
    if (requestedLink == null) {
      list("", settings);
    } else {
      String link = requestedLink;
      requestedLink = null;
      String version=Uri.parse(link).getFragment();
      if (version!=null && version.matches("resume=[a-f0-9]{64}")) {
        download(link.substring(0,link.indexOf('#')),true,settings,false,version.substring(7));
      } else promptLink(link, settings);
    }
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
                int offset = syncing ? 0 : 2;
                String[] names = new String[entries.length() + offset];
                if (offset > 0) {
                  names[0] = "Browse Library catalogue…";
                  names[1] = "Open file link…";
                }
                for (int i = 0; i < entries.length(); i++) {
                  JSONObject e = entries.getJSONObject(i);
                  names[i + offset] = e.getString("name") + (e.getBoolean("folder") ? "/" : "");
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
                                  (syncing ? "Upload to · " : "Nextcloud · ")
                                      + Uri.decode(Uri.parse(path).getLastPathSegment()))
                              .setItems(
                                  names,
                                  (d, index) -> {
                                    if (index < offset) {
                                      if (index == 0) cataloguePage(new ArrayList<>(), "", "");
                                      else promptLink("", null);
                                      return;
                                    }
                                    JSONObject entry = entries.optJSONObject(index - offset);
                                    if (entry.optBoolean("folder")) list(entry.optString("href"));
                                    else if (syncing) confirmSync(entry, null);
                                    else download(entry.toString(), false);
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

  private <T> void catalogueRequest(
      String label, java.util.concurrent.Callable<T> request, Consumer<T> success, Runnable back) {
    int token = ++generation;
    ProgressDialog wait = progress(label);
    new Thread(
            () -> {
              try {
                T result = request.call();
                activity.runOnUiThread(
                    () -> {
                      if (!active(token)) return;
                      wait.dismiss();
                      success.accept(result);
                    });
              } catch (Exception e) {
                activity.runOnUiThread(
                    () -> {
                      if (!active(token)) return;
                      wait.dismiss();
                      new AlertDialog.Builder(activity)
                          .setTitle("Library catalogue")
                          .setMessage(e.getMessage())
                          .setPositiveButton("Back", (d, w) -> back.run())
                          .show();
                    });
              }
            },
            "Library catalogue")
        .start();
  }

  private void cataloguePage(ArrayList<JSONObject> pages, String href, String query) {
    final String server = address, login = user, secret = password;
    catalogueRequest(
        "Reading catalogue…",
        () -> new JSONObject(Native.cloudCatalogue(server, login, secret, href, query)),
        page -> {
          pages.add(page);
          showCatalogue(pages);
        },
        () -> showCatalogue(pages));
  }

  private void showCatalogue(ArrayList<JSONObject> pages) {
    if (pages.isEmpty()) {
      list(parents.isEmpty() ? "" : parents.get(parents.size() - 1));
      return;
    }
    JSONObject page = pages.get(pages.size() - 1);
    JSONArray rows = page.optJSONArray("entries");
    String[] labels = new String[rows.length()];
    for (int i = 0; i < rows.length(); i++) {
      JSONObject row = rows.optJSONObject(i);
      String author = row.optString("author");
      labels[i] = row.optString("title") + (author.isEmpty() ? "" : " · " + author);
    }
    AlertDialog.Builder menu =
        new AlertDialog.Builder(activity)
            .setTitle(page.optString("title"))
            .setItems(
                labels,
                (d, i) -> {
                  JSONObject row = rows.optJSONObject(i);
                  if (row.isNull("book")) cataloguePage(pages, row.optString("href"), "");
                  else cataloguePublication(pages, row, null);
                })
            .setNegativeButton(
                pages.size() == 1 ? "Back to Files" : "Back",
                (d, w) -> {
                  pages.remove(pages.size() - 1);
                  showCatalogue(pages);
                });
    if (labels.length == 0) menu.setMessage("No matching books or collections.");
    if (!page.isNull("next"))
      menu.setPositiveButton(
          "Next page", (d, w) -> cataloguePage(pages, page.optString("next"), ""));
    if (!page.isNull("search"))
      menu.setNeutralButton(
          "Search",
          (d, w) -> {
            EditText term = new EditText(activity);
            term.setSingleLine(true);
            term.setHint("Title or author");
            new AlertDialog.Builder(activity)
                .setTitle("Search Library")
                .setView(term)
                .setNegativeButton("Back", (dialog, which) -> showCatalogue(pages))
                .setPositiveButton(
                    "Search",
                    (dialog, which) -> {
                      String q = term.getText().toString().trim();
                      if (q.isEmpty()) showCatalogue(pages);
                      else cataloguePage(pages, page.optString("search"), q);
                    })
                .show();
          });
    menu.show();
  }

  private void cataloguePublication(
      ArrayList<JSONObject> pages, JSONObject row, android.graphics.Bitmap cover) {
    AlertDialog.Builder dialog =
        new AlertDialog.Builder(activity)
            .setTitle(row.optString("title"))
            .setNegativeButton("Back", (d, w) -> showCatalogue(pages))
            .setPositiveButton(
                "Download and open",
                (d, w) -> download(row.optJSONObject("book").toString(), false, null, true));
    if (!row.optString("author").isEmpty()) dialog.setMessage(row.optString("author"));
    if (cover != null) {
      ImageView image = new ImageView(activity);
      image.setAdjustViewBounds(true);
      image.setMaxHeight((int) (220 * activity.getResources().getDisplayMetrics().density));
      image.setImageBitmap(cover);
      dialog.setView(image);
    } else if (!row.isNull("cover")) {
      final String server = address, login = user, secret = password;
      dialog.setNeutralButton(
          "Show cover",
          (d, w) ->
              catalogueRequest(
                  "Reading cover…",
                  () -> {
                    byte[] bytes = Native.cloudCover(server, login, secret, row.optString("cover"));
                    android.graphics.BitmapFactory.Options opts =
                        new android.graphics.BitmapFactory.Options();
                    opts.inJustDecodeBounds = true;
                    android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.length, opts);
                    if (opts.outWidth < 1
                        || opts.outHeight < 1
                        || opts.outWidth > 4096
                        || opts.outHeight > 4096)
                      throw new IOException("Cannot display this cover.");
                    opts.inSampleSize = 1;
                    while (Math.max(opts.outWidth, opts.outHeight) / opts.inSampleSize > 512)
                      opts.inSampleSize *= 2;
                    opts.inJustDecodeBounds = false;
                    android.graphics.Bitmap decoded =
                        android.graphics.BitmapFactory.decodeByteArray(
                            bytes, 0, bytes.length, opts);
                    if (decoded == null) throw new IOException("Cannot display this cover.");
                    return decoded;
                  },
                  bitmap -> cataloguePublication(pages, row, bitmap),
                  () -> cataloguePublication(pages, row, null)));
    }
    dialog.show();
  }

  private void promptLink(String link, SharedPreferences.Editor connectedSettings) {
    EditText input = new EditText(activity);
    input.setSingleLine();
    input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
    input.setHint("https://…/f/123");
    input.setText(link);
    new AlertDialog.Builder(activity)
        .setTitle("Open Nextcloud file link")
        .setMessage("Account: " + user)
        .setView(input)
        .setNegativeButton("Cancel", null)
        .setPositiveButton(
            "Open link",
            (d, w) -> download(input.getText().toString().trim(), true, connectedSettings))
        .show();
  }

  private String pathKey(JSONObject entry) {
    String scope = prefs.getString("tree", "") + "/" + user + "/";
    String href = entry.optString("href");
    String old = "copy/" + scope + href;
    String stable =
        "copy2/" + scope + href.substring(0, href.lastIndexOf('/') + 1) + entry.optString("name");
    return !prefs.contains(stable) && prefs.contains(old) ? old : stable;
  }

  private String copyKey(JSONObject entry) {
    if (entry.isNull("file_id")) return pathKey(entry);
    return "copy3/"
        + new JSONArray()
            .put(prefs.getString("tree", ""))
            .put(user)
            .put(address.trim().replaceAll("/+$", ""))
            .put(entry.optString("file_id"));
  }

  private JSONObject previousCopy(String key, JSONObject entry) throws JSONException {
    if (prefs.contains(key)) return new JSONObject(prefs.getString(key, "{}"));
    JSONObject previous = new JSONObject(prefs.getString(pathKey(entry), "{}"));
    String tag = entry.optString("etag");
    return !tag.isEmpty() && tag.equals(previous.optString("etag")) ? previous : new JSONObject();
  }

  void editedBook(Intent data) {
    JSONObject entry = pendingEntry;
    pendingEntry = null;
    if (data != null && data.getData() != null && entry != null) {
      Uri uri = data.getData();
      String name = DocumentAccess.name(activity, uri);
      String remote = entry.optString("name");
      if (!name.toLowerCase(Locale.ROOT)
          .endsWith(remote.substring(remote.lastIndexOf('.')).toLowerCase(Locale.ROOT))) {
        error(new IOException("Choose the same file format as the remote book."));
      } else {
        DocumentAccess.retain(activity, uri);
        confirmSync(entry, uri);
      }
    }
  }

  private void confirmSync(JSONObject entry, Uri selected) {
    final String key = copyKey(entry);
    try {
      JSONObject previous = previousCopy(key, entry);
      if (!previous.has("uri"))
        throw new IOException("Download this book to the chosen folder before syncing changes.");
      String tag = previous.getString("etag");
      if (tag.isEmpty() || !tag.equals(entry.optString("etag")))
        throw new IOException(
            "The server revision differs from the downloaded copy. Download and review it before"
                + " syncing.");
      Uri original = Uri.parse(previous.getString("uri"));
      Uri local =
          selected == null
              ? Uri.parse(previous.optString("source", original.toString()))
              : selected;
      String name = DocumentAccess.name(activity, local);
      CheckBox rename = new CheckBox(activity);
      rename.setText("Also rename on Nextcloud to " + name);
      AlertDialog.Builder confirm = new AlertDialog.Builder(activity);
      if (!name.equals(entry.getString("name"))) confirm.setView(rename);
      confirm
          .setTitle("Upload edited book to Nextcloud?")
          .setMessage(
              "Local file: "
                  + DocumentAccess.name(activity, local)
                  + "\n\nReplace remote file: "
                  + entry.getString("href")
                  + "\n\n"
                  + "Uploads the book file. Reading positions and notes saved in RustReader stay on"
                  + " this device.")
          .setNegativeButton("Cancel", null)
          .setNeutralButton(
              "Choose edited file…",
              (d, w) -> {
                pendingEntry = entry;
                activity.startActivityForResult(DocumentAccess.picker(local), EDITED_BOOK);
              })
          .setPositiveButton(
              "Upload file",
              (d, w) -> upload(key, entry, previous, local, rename.isChecked() ? name : null))
          .show();
    } catch (Exception e) {
      error(e);
    }
  }

  private void upload(
      String key, JSONObject entry, JSONObject previous, Uri local, String newName) {
    int token = ++generation;
    String server = address, login = user, secret = password;
    ProgressDialog status = new ProgressDialog(activity);
    status.setMessage("Uploading edited book…");
    status.setCancelable(false);
    status.show();
    new Thread(
            () -> {
              File snapshot = null;
              try {
                snapshot =
                    File.createTempFile("nextcloud-upload-", ".book", activity.getCacheDir());
                String hash;
                try (InputStream input = activity.getContentResolver().openInputStream(local);
                    OutputStream out = new FileOutputStream(snapshot)) {
                  if (input == null) throw new IOException("Cannot read the selected local book.");
                  hash = digest(input, token, out);
                }
                if (snapshot.length() == 0) throw new IOException("The selected file is empty.");
                String message = "The local and downloaded copies already match.";
                JSONObject remote =
                    new JSONObject(
                        Native.cloudBook(server, login, secret, entry.toString(), false));
                if (!previous.getString("etag").equals(remote.getString("etag")))
                  throw new IOException(
                      "The remote book changed. Download and review it before syncing.");
                String currentKey = key;
                String completed = "";
                try {
                  previous.put("source", local.toString());
                  if (!hash.equals(previous.getString("digest"))) {
                    String tag =
                        Native.cloudUpload(
                            server,
                            login,
                            secret,
                            remote.getString("href"),
                            previous.getString("etag"),
                            snapshot.getAbsolutePath());
                    completed = "Edits uploaded under the original name. ";
                    remote.put("etag", tag);
                    previous.put("etag", tag).put("digest", hash);
                    saveRecord(key, previous, null);
                    String next =
                        Native.cloudRevision(server, login, secret, remote.toString(), hash);
                    previous.put("etag", next);
                    remote.put("etag", next);
                    saveRecord(key, previous, null);
                    message = "Uploaded " + remote.getString("name") + " to Nextcloud.";
                  }
                  if (newName != null) {
                    remote =
                        new JSONObject(
                            Native.cloudRename(server, login, secret, remote.toString(), newName));
                    completed = "Renamed to " + newName + " on Nextcloud. ";
                    currentKey = copyKey(remote);
                    previous.put("etag", remote.getString("etag"));
                    saveRecord(currentKey, previous, key);
                    previous.put(
                        "etag",
                        Native.cloudRevision(server, login, secret, remote.toString(), hash));
                    message = "Uploaded as " + newName + " on Nextcloud.";
                  }
                  saveRecord(currentKey, previous, null);
                } catch (Exception failure) {
                  throw new IOException(completed + failure.getMessage(), failure);
                }
                String result = message;
                activity.runOnUiThread(
                    () -> {
                      if (active(token)) {
                        status.dismiss();
                        Toast.makeText(activity, result, Toast.LENGTH_LONG).show();
                      }
                    });
              } catch (Exception e) {
                activity.runOnUiThread(
                    () -> {
                      if (active(token)) {
                        status.dismiss();
                        error(e);
                      }
                    });
              } finally {
                if (snapshot != null) snapshot.delete();
              }
            },
            "Nextcloud upload")
        .start();
  }

  private void saveRecord(String key, JSONObject record, String obsolete) throws IOException {
    SharedPreferences.Editor change = prefs.edit().putString(key, record.toString());
    if (obsolete != null && !key.equals(obsolete)) change.remove(obsolete);
    if (!change.commit()) throw new IOException("Could not save the sync revision on this device.");
  }

  private Uri verifiedCopy(JSONObject record, int token) throws Exception {
    if (!record.has("uri")) return null;
    Uri stored = Uri.parse(record.getString("uri"));
    try (InputStream in = activity.getContentResolver().openInputStream(stored)) {
      if (in != null && record.getString("digest").equals(digest(in, token, null))) return stored;
    } catch (FileNotFoundException | SecurityException ignored) {
    }
    return null;
  }

  private void download(String selection, boolean link) {
    download(selection, link, null);
  }

  private void download(
      String selection, boolean link, SharedPreferences.Editor connectedSettings) {
    download(selection, link, connectedSettings, false);
  }

  private void download(
      String selection,
      boolean link,
      SharedPreferences.Editor connectedSettings,
      boolean catalogue) {
    download(selection,link,connectedSettings,catalogue,null);
  }

  private void download(String selection, boolean link, SharedPreferences.Editor connectedSettings,
      boolean catalogue,String version) {
    int token = ++generation;
    ProgressDialog wait = progress("Preparing download…");
    final String server = address, login = user, secret = password;
    final Uri tree = Uri.parse(prefs.getString("tree", ""));
    new Thread(
            () -> {
              File tmp = null;
              Uri created = null;
              try {
                JSONObject entry =
                    new JSONObject(
                        catalogue
                            ? selection
                            : Native.cloudBook(server, login, secret, selection, link));
                if (!active(token)) return;
                if (connectedSettings != null) connectedSettings.apply();
                String key = copyKey(entry);
                String tag = entry.optString("etag", "");
                JSONObject previous = previousCopy(key, entry);
                Uri local = null;
                if (entry.optBoolean("strongRevision") && tag.equals(previous.optString("etag")))
                  local = verifiedCopy(previous, token);
                if (local != null && !prefs.contains(key))
                  saveRecord(key, previous, pathKey(entry));
                String hash = null;
                if (local == null) {
                  if (!active(token)) return;
                  tmp = File.createTempFile("nextcloud-", ".part", activity.getCacheDir());
                  long[] last = {0};
                  hash =
                      Native.cloudDownload(
                          server,
                          login,
                          secret,
                          entry.toString(),
                          tmp.getAbsolutePath(),
                          catalogue,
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
                  if ((catalogue || !entry.isNull("file_id"))
                      && hash.equals(previous.optString("digest"))) {
                    local = verifiedCopy(previous, token);
                    if (local != null) saveRecord(key, previous.put("etag", tag), pathKey(entry));
                  }
                }
                if (local == null) {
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
                  saveRecord(
                      key,
                      new JSONObject()
                          .put("uri", local.toString())
                          .put("etag", tag)
                          .put("digest", hash),
                      pathKey(entry));
                  created = null;
                }
                final Uri result = local;
                activity.runOnUiThread(
                    () -> {
                      if (active(token)) {
                        wait.dismiss();
                        resumeGeneration=version;
                        resumeUri=version==null?null:result;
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

  private String digest(InputStream in, int token, OutputStream output) throws Exception {
    MessageDigest md = MessageDigest.getInstance("SHA-256");
    byte[] buf = new byte[65536];
    int n;
    while ((n = in.read(buf)) != -1) {
      if (!active(token)) throw new IOException("Cancelled");
      if (output != null) output.write(buf, 0, n);
      md.update(buf, 0, n);
    }
    StringBuilder hex = new StringBuilder();
    for (byte b : md.digest()) hex.append(String.format(Locale.ROOT, "%02x", b & 255));
    return hex.toString();
  }
}
