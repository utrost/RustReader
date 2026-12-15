package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.net.Uri;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.concurrent.ExecutorService;
import java.util.regex.*;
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
        .setPositiveButton(
            "Forget",
            (dialog, which) ->
                activity
                    .getSharedPreferences("library-place-v1", 0)
                    .edit()
                    .remove(key)
                    .remove("unsent:" + key)
                    .apply())
        .show();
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

  static String quote(String text, int offset) throws Exception {
    String candidate =
        text.substring(offset, Math.min(text.length(), offset + 512))
            .trim()
            .split("[\\r\\n]", 2)[0]
            .replaceAll("[\\s\\p{Z}\\u0085]+", " ")
            .trim();
    candidate =
        candidate
            .substring(
                0,
                candidate.offsetByCodePoints(
                    0, Math.min(96, candidate.codePointCount(0, candidate.length()))))
            .trim();
    try {
      locate(text, candidate);
      return candidate;
    } catch (IOException ambiguous) {
      /* include following context */
    }
    String value =
        text.substring(offset, Math.min(text.length(), offset + 512))
            .replaceAll("[\\s\\p{Z}\\u0085]+", " ")
            .trim();
    value =
        value
            .substring(
                0,
                value.offsetByCodePoints(0, Math.min(96, value.codePointCount(0, value.length()))))
            .trim();
    locate(text, value);
    return value;
  }

  static int locate(String text, String quote) throws IOException {
    if (quote.isEmpty() || quote.codePointCount(0, quote.length()) > 96)
      throw new IOException("Invalid passage excerpt.");
    StringBuilder pattern = new StringBuilder();
    for (String word : quote.split(" ")) {
      if (pattern.length() > 0) pattern.append("[\\s\\p{Z}\\u0085]+");
      pattern.append(Pattern.quote(word));
    }
    Matcher m = Pattern.compile(pattern.toString()).matcher(text);
    if (!m.find()) throw new IOException("Passage absent in this edition.");
    int start = m.start();
    if (m.find(start + Character.charCount(text.codePointAt(start))))
      throw new IOException("This passage occurs more than once.");
    return start;
  }

  void verify(JSONObject e) throws Exception {
    long size = e.getLong("bytes");
    if (size < 1 || size > 2147483648L || !e.getString("file").matches("[1-9][0-9]{0,18}"))
      throw new IOException("Invalid file identity.");
    for (String key : new String[] {"revision", "binding", "sha256"})
      if (!e.getString(key).matches("[a-f0-9]{64}")) throw new IOException("Invalid edition.");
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
            android.content.SharedPreferences prefs =
                activity.getSharedPreferences("library-place-v1", 0);
            JSONObject token = new JSONObject(prefs.getString("unsent:" + key, ""));
            JSONObject edition = token.getJSONObject("edition");
            JSONObject paired = new JSONObject(prefs.getString(key, ""));
            for (String field : new String[] {"file", "revision", "binding", "sha256", "bytes"}) {
              if (!edition.getString(field).equals(paired.getString(field)))
                throw new IOException("The unsent place belongs to a different edition.");
            }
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
    return point.has("page") ? "page "+point.optInt("page") : "section "+(1+point.optInt("section"))+" · "+point.optString("quote");
  }

  void sync(CloudBrowser cloud, boolean pull) { sync(cloud,pull,null); }

  void sync(CloudBrowser cloud, boolean pull,String expected) {
    worker.execute(
        () -> {
          try {
            android.content.SharedPreferences prefs =
                activity.getSharedPreferences("library-place-v1", 0);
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
              if (!prefs.edit().putString("unsent:" + key, unsent).commit())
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
            if (expected!=null && !expected.equals(next))
              throw new IOException("The published place changed. Pull the latest place to review it.");
            if (pull) {
              if (reply.getJSONArray("places").length() == 0)
                throw new IOException("Publish a reading place in Library first.");
              JSONObject p = reply.getJSONArray("places").getJSONObject(0).getJSONObject("passage"),
                  remote = p.getJSONObject("edition");
              if (!p.getString("protocol").equals("library-passage") || p.getInt("version") != 1)
                throw new IOException("Invalid Library reading place.");
              for (String field : new String[] {"file", "revision", "binding", "sha256", "bytes"})
                if (!remote.getString(field).equals(edition.getString(field)))
                  throw new IOException("The paired file or revision differs.");
              JSONObject incoming=p.getJSONObject("point");
              Runnable jump = reader.resolve(incoming);
              JSONObject local=expected==null?incoming:reader.current();
              String previous=prefs.getString("baseline:"+key,"");
              boolean conflict=expected!=null && !local.toString().equals(previous)
                  && !local.toString().equals(incoming.toString());
              activity.runOnUiThread(
                  () -> {
                    if (reader.active()) {
                      Runnable apply=()->{
                        if (!reader.active()) return;
                        jump.run();
                        prefs.edit().putString(versionKey,next).putString("baseline:"+key,incoming.toString()).apply();
                      };
                      if (conflict) new android.app.AlertDialog.Builder(activity)
                          .setTitle("Choose a reading place")
                          .setMessage("Here: "+label(local)+"\nLibrary: "+label(incoming))
                          .setNegativeButton("Stay here",null)
                          .setPositiveButton("Use Library place",(d,w)->apply.run()).show();
                      else apply.run();
                    }
                  });
            } else {
              prefs.edit().putString(versionKey,next).putString("baseline:"+key,new JSONObject(body).getJSONObject("passage").getJSONObject("point").toString()).apply();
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
            android.content.SharedPreferences prefs =
                activity.getSharedPreferences("library-place-v1", 0);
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
                for (String field : new String[] {"file", "revision", "binding", "sha256", "bytes"})
                  if (!old.getString(field).equals(edition.getString(field)))
                    throw new IOException("Paired to a different edition.");
              }
              verify(edition);
              Runnable jump = reader.resolve(token.getJSONObject("point"));
              activity.runOnUiThread(
                  () -> {
                    if (!reader.active()) return;
                    prefs.edit().putString(key,edition.toString()).putString("baseline:"+key,token.optJSONObject("point").toString()).apply();
                    jump.run();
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
