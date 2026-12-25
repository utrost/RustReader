package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.concurrent.ExecutorService;
import org.json.JSONObject;

/** Explicit file exchange. A picker grants access to the selected JSON document only. */
final class LibraryPlace {
  static final int IMPORT = 481, EXPORT = 482;

  interface Point {
    JSONObject current() throws Exception;

    Runnable resolve(JSONObject point) throws Exception;

    boolean active();
  }

  final Activity activity;
  final Uri source;
  final ExecutorService worker;
  final String key;
  final Point reader;

  LibraryPlace(
      Activity activity, Uri source, String identity, ExecutorService worker, Point reader) {
    this.activity = activity;
    this.source = source;
    this.key = identity;
    this.worker = worker;
    this.reader = reader;
  }

  static void forget(Activity activity, String key) {
    new AlertDialog.Builder(activity)
        .setTitle("Forget Library pairing")
        .setMessage("Remove the pairing for this book? Reading progress will be kept.")
        .setNegativeButton("Cancel", null)
        .setPositiveButton("Forget", (dialog, which) -> clearPairing(activity, key))
        .show();
  }

  static synchronized void clearPairing(Activity activity, String key) {
    SharedPreferences prefs = activity.getSharedPreferences("library-place-v1", 0);
    SharedPreferences.Editor edit =
        prefs.edit().remove(key).remove("unsent:" + key).remove("baseline:" + key);
    String binding = bindingOf(prefs.getString(key, ""));
    if (!binding.isEmpty()) {
      boolean shared = false;
      for (java.util.Map.Entry<String, ?> entry : prefs.getAll().entrySet()) {
        // Only the pairing records carry a top-level edition binding.
        if (!key.equals(entry.getKey())
            && binding.equals(bindingOf(String.valueOf(entry.getValue())))) {
          shared = true;
          break;
        }
      }
      if (!shared) edit.remove("generation:" + binding);
    }
    edit.apply();
  }

  // Serialize the check and update with forget, including replies that arrive after a dialog
  // closes.
  static synchronized boolean updatePairing(
      SharedPreferences prefs, String key, String expected, SharedPreferences.Editor edit) {
    if (!java.util.Objects.equals(expected, prefs.getString(key, null))) return false;
    if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) {
      edit.apply();
      return true;
    }
    return edit.commit();
  }

  private static String bindingOf(String record) {
    try {
      return new JSONObject(record).optString("binding");
    } catch (org.json.JSONException invalid) {
      return "";
    }
  }

  void pick(boolean load) {
    Intent intent = new Intent(load ? Intent.ACTION_OPEN_DOCUMENT : Intent.ACTION_CREATE_DOCUMENT);
    intent.addCategory(Intent.CATEGORY_OPENABLE);
    intent.setType("application/json");
    if (!load) intent.putExtra(Intent.EXTRA_TITLE, "reading-place.json");
    activity.startActivityForResult(intent, load ? IMPORT : EXPORT);
  }

  private static String hex(byte[] value) {
    final char[] chars = "0123456789abcdef".toCharArray(), result = new char[value.length * 2];
    for (int i = 0; i < value.length; i++) {
      result[i * 2] = chars[(value[i] & 255) >>> 4];
      result[i * 2 + 1] = chars[value[i] & 15];
    }
    return new String(result);
  }

  static String resource(String path) throws Exception {
    return hex(MessageDigest.getInstance("SHA-256").digest(path.getBytes(StandardCharsets.UTF_8)));
  }

  private static boolean sameEdition(JSONObject a, JSONObject b) throws Exception {
    return Native.checkedEdition(a.toString()).equals(Native.checkedEdition(b.toString()));
  }

  void verify(JSONObject e) throws Exception {
    Native.checkedEdition(e.toString());
    long size = e.getLong("bytes");
    MessageDigest md = MessageDigest.getInstance("SHA-256");
    try (InputStream f = activity.getContentResolver().openInputStream(source)) {
      if (f == null) throw new IOException("Book unavailable.");
      byte[] buf = new byte[65536];
      long n = 0;
      int count;
      while ((count = f.read(buf)) != -1) {
        if (Thread.currentThread().isInterrupted() || activity.isDestroyed())
          throw new IOException("Cancelled.");
        if ((n += count) > size) throw new IOException("The local edition differs.");
        md.update(buf, 0, count);
      }
      if (n != size || !hex(md.digest()).equals(e.getString("sha256")))
        throw new IOException("The local edition differs.");
    }
  }

  void restoreUnsent() {
    worker.execute(
        () -> {
          try {
            SharedPreferences prefs = activity.getSharedPreferences("library-place-v1", 0);
            JSONObject token = new JSONObject(prefs.getString("unsent:" + key, ""));
            JSONObject edition = token.getJSONObject("edition");
            JSONObject paired = new JSONObject(prefs.getString(key, ""));
            if (!sameEdition(edition, paired))
              throw new IOException("The unsent place belongs to a different edition.");
            verify(edition);
            Runnable jump = reader.resolve(token.getJSONObject("point"));
            activity.runOnUiThread(
                () -> {
                  if (reader.active()) jump.run();
                });
          } catch (Exception e) {
            message(
                e.getMessage() == null ? "Could not restore the unsent place." : e.getMessage());
          }
        });
  }

  private static String label(JSONObject point) {
    return point.has("page")
        ? "page " + point.optInt("page")
        : "section " + (1 + point.optInt("section")) + " · " + point.optString("quote");
  }

  static void choosePlace(
      Activity activity, JSONObject local, JSONObject incoming, Runnable apply) {
    new AlertDialog.Builder(activity)
        .setTitle("Choose a reading place")
        .setMessage("Here: " + label(local) + "\nLibrary: " + label(incoming))
        .setNegativeButton("Stay here", null)
        .setPositiveButton("Use Library place", (dialog, which) -> apply.run())
        .show();
  }

  void sync(CloudBrowser cloud, boolean pull) {
    sync(cloud, pull, null);
  }

  void sync(CloudBrowser cloud, boolean pull, String expected) {
    worker.execute(
        () -> {
          try {
            SharedPreferences prefs = activity.getSharedPreferences("library-place-v1", 0);
            String paired = prefs.getString(key, null);
            if (paired == null)
              throw new IOException("First import a reading place from this book in Library.");
            JSONObject edition = new JSONObject(paired);
            verify(edition);
            String versionKey = "generation:" + edition.getString("binding");
            String body = "";
            if (!pull) {
              JSONObject token =
                  new JSONObject()
                      .put("protocol", "library-passage")
                      .put("version", 1)
                      .put("edition", edition)
                      .put("point", reader.current());
              body =
                  new JSONObject()
                      .put("generation", prefs.getString(versionKey, resource("")))
                      .put("passage", token)
                      .toString();
            }
            JSONObject reply;
            try {
              reply =
                  new JSONObject(
                      cloud.passage(
                          edition.getString("file"), edition.getString("revision"), body));
            } catch (Exception error) {
              if (pull) throw error;
              String unsent = new JSONObject(body).getJSONObject("passage").toString();
              if (!updatePairing(
                  prefs, key, paired, prefs.edit().putString("unsent:" + key, unsent)))
                throw new IOException(
                    "Publish failed and the unsent place could not be saved.", error);
              throw new IOException(
                  error.getMessage() + " Your unsent place was saved on this device.", error);
            }
            if (!reply.getString("protocol").equals("library-passage")
                || reply.getInt("version") != 1)
              throw new IOException("Unsupported Library passage protocol.");
            String next = reply.getString("generation");
            if (!next.matches("[a-f0-9]{64}")) throw new IOException("Invalid Library generation.");
            if (expected != null && !expected.equals(next))
              throw new IOException(
                  "The published place changed. Pull the latest place to review it.");
            if (pull) {
              if (reply.getJSONArray("places").length() == 0)
                throw new IOException("Publish a reading place in Library first.");
              JSONObject p = reply.getJSONArray("places").getJSONObject(0).getJSONObject("passage"),
                  remote = p.getJSONObject("edition");
              if (!p.getString("protocol").equals("library-passage") || p.getInt("version") != 1)
                throw new IOException("Invalid Library reading place.");
              if (!sameEdition(remote, edition))
                throw new IOException("The paired file or revision differs.");
              JSONObject incoming = p.getJSONObject("point");
              Runnable jump = reader.resolve(incoming);
              JSONObject local = expected == null ? incoming : reader.current();
              String previous = prefs.getString("baseline:" + key, "");
              boolean conflict =
                  expected != null
                      && Native.passageConflict(local.toString(), previous, incoming.toString());
              activity.runOnUiThread(
                  () -> {
                    if (reader.active()) {
                      Runnable apply =
                          () -> {
                            if (!reader.active()) return;
                            if (updatePairing(
                                prefs,
                                key,
                                paired,
                                prefs
                                    .edit()
                                    .putString(versionKey, next)
                                    .putString("baseline:" + key, incoming.toString()))) jump.run();
                          };
                      if (conflict) choosePlace(activity, local, incoming, apply);
                      else apply.run();
                    }
                  });
            } else {
              String point =
                  new JSONObject(body).getJSONObject("passage").getJSONObject("point").toString();
              if (!updatePairing(
                  prefs,
                  key,
                  paired,
                  prefs.edit().putString(versionKey, next).putString("baseline:" + key, point))) {
                throw new IOException(
                    "Published, but the local pairing changed or could not be saved.");
              }
              message("Published your reading place.");
            }
          } catch (Exception e) {
            message(e.getMessage() == null ? "Could not sync this reading place." : e.getMessage());
          }
        });
  }

  void finish(boolean load, Uri file) {
    if (file == null || !reader.active()) return;
    if (DocumentAccess.sameFile(activity, source, file)) {
      message("Choose a separate reading place file.");
      return;
    }
    worker.execute(
        () -> {
          try {
            SharedPreferences prefs = activity.getSharedPreferences("library-place-v1", 0);
            String paired = prefs.getString(key, null);
            if (load) {
              ByteArrayOutputStream data = new ByteArrayOutputStream();
              try (InputStream in = activity.getContentResolver().openInputStream(file)) {
                byte[] buf = new byte[1024];
                int n;
                if (in == null) throw new IOException("File unavailable.");
                while ((n = in.read(buf)) != -1) {
                  if (data.size() + n > 8192) throw new IOException("Reading place exceeds 8 KiB.");
                  data.write(buf, 0, n);
                }
              }
              JSONObject token = new JSONObject(data.toString("UTF-8")),
                  edition = token.getJSONObject("edition");
              if (!token.getString("protocol").equals("library-passage")
                  || token.getInt("version") != 1) throw new IOException("Unsupported version.");
              if (paired != null) {
                JSONObject old = new JSONObject(paired);
                if (!sameEdition(old, edition))
                  throw new IOException("Paired to a different edition.");
              }
              verify(edition);
              Runnable jump = reader.resolve(token.getJSONObject("point"));
              activity.runOnUiThread(
                  () -> {
                    if (!reader.active()) return;
                    if (updatePairing(
                        prefs,
                        key,
                        paired,
                        prefs
                            .edit()
                            .putString(key, edition.toString())
                            .putString(
                                "baseline:" + key, token.optJSONObject("point").toString()))) {
                      jump.run();
                    }
                  });
            } else {
              if (paired == null)
                throw new IOException("Import a reading place from this book in Library first.");
              JSONObject edition = new JSONObject(paired);
              verify(edition);
              byte[] bytes =
                  new JSONObject()
                      .put("protocol", "library-passage")
                      .put("version", 1)
                      .put("edition", edition)
                      .put("point", reader.current())
                      .toString()
                      .getBytes(StandardCharsets.UTF_8);
              try (OutputStream out = activity.getContentResolver().openOutputStream(file, "wt")) {
                if (out == null) throw new IOException("Destination unavailable.");
                out.write(bytes);
              }
              message("Reading place exported.");
            }
          } catch (Exception e) {
            message(
                e.getMessage() == null ? "Could not exchange this reading place." : e.getMessage());
          }
        });
  }

  private void message(String text) {
    activity.runOnUiThread(
        () -> {
          if (!activity.isDestroyed() && !activity.isFinishing())
            new AlertDialog.Builder(activity).setMessage(text).setPositiveButton("OK", null).show();
        });
  }
}
