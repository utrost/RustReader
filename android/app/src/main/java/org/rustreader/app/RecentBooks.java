package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.util.ArrayList;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class RecentBooks {
  private static final String HISTORY = "recent-books";
  private static final int LIMIT = 10;

  private static ArrayList<JSONObject> read(Context context) {
    ArrayList<JSONObject> books = new ArrayList<>();
    try {
      JSONArray rows = new JSONArray(Positions.app(context).getString(HISTORY, "[]"));
      for (int i = 0; i < rows.length() && books.size() < LIMIT; i++) {
        JSONObject row = rows.optJSONObject(i);
        if (row != null && row.has("uri") && row.has("id")) books.add(row);
      }
    } catch (JSONException ignored) {
    }
    return books;
  }

  static synchronized void opened(Context context, Uri uri, String id, String name, String node) {
    ArrayList<JSONObject> books = read(context);
    books.removeIf(row -> id.equals(row.optString("id")));
    try {
      JSONObject row =
          new JSONObject()
              .put("uri", uri.toString())
              .put("id", id)
              .put("name", name)
              .put("node", node);
      books.add(0, row);
      if (books.size() > LIMIT) books.remove(LIMIT);
      Positions.app(context)
          .edit()
          .putString(HISTORY, new JSONArray(books).toString())
          .putString("last", uri.toString())
          .apply();
    } catch (JSONException impossible) {
      throw new IllegalStateException(impossible);
    }
  }

  static synchronized void renamed(
      Context context, Uri source, Uri updated, String id, String name, String node) {
    ArrayList<JSONObject> books = read(context);
    for (JSONObject row : books) {
      if (!id.equals(row.optString("id"))) continue;
      try {
        row.put("uri", updated.toString()).put("name", name).put("node", node);
        SharedPreferences prefs = Positions.app(context);
        SharedPreferences.Editor edit =
            prefs.edit().putString(HISTORY, new JSONArray(books).toString());
        if (source.toString().equals(prefs.getString("last", "")))
          edit.putString("last", updated.toString());
        edit.apply();
      } catch (JSONException impossible) {
        throw new IllegalStateException(impossible);
      }
      return;
    }
  }

  static void show(Activity activity, Consumer<Uri> open) {
    ArrayList<JSONObject> books = read(activity);
    String[] labels = new String[books.size()];
    java.util.HashSet<String> names = new java.util.HashSet<>();
    java.util.HashSet<String> duplicates = new java.util.HashSet<>();
    for (JSONObject book : books) {
      String name = book.optString("name");
      if (!names.add(name)) duplicates.add(name);
    }
    java.util.HashSet<Uri> locations = new java.util.HashSet<>();
    for (int i = 0; i < books.size(); i++) {
      JSONObject book = books.get(i);
      String name = book.optString("name");
      labels[i] = name;
      if (duplicates.contains(name)) {
        Uri uri = Uri.parse(book.optString("uri"));
        labels[i] +=
            "\n"
                + (locations.add(uri)
                    ? uri.getAuthority() + uri.getPath()
                    : "Previous file at this location");
      }
    }
    AlertDialog.Builder list =
        new AlertDialog.Builder(activity).setTitle("Recent books").setNegativeButton("Close", null);
    if (books.isEmpty()) list.setMessage("Books you open will appear here.");
    else list.setItems(labels, (dialog, index) -> reopen(activity, books.get(index), open));
    list.show();
  }

  static boolean restore(Activity activity, Uri last, Consumer<Uri> open) {
    for (JSONObject row : read(activity))
      if (last.toString().equals(row.optString("uri"))) {
        reopen(activity, row, open);
        return true;
      }
    return false;
  }

  private static void reopen(Activity activity, JSONObject book, Consumer<Uri> open) {
    Uri uri = Uri.parse(book.optString("uri"));
    new Thread(
            () -> {
              Uri handle = DocumentAccess.readableHandle(activity, uri);
              boolean readable = false;
              if (handle != null) {
                try (ParcelFileDescriptor fd =
                    activity.getContentResolver().openFileDescriptor(handle, "r")) {
                  String expected = book.optString("node");
                  readable =
                      fd != null
                          && (expected.isEmpty() || expected.equals(DocumentAccess.node(fd)));
                } catch (Exception unavailable) {
                  /* The picker can grant a new handle. */
                }
              }
              final boolean found = readable;
              activity.runOnUiThread(
                  () -> {
                    if (activity.isDestroyed() || activity.isFinishing()) return;
                    if (found) open.accept(handle);
                    else
                      new AlertDialog.Builder(activity)
                          .setTitle("Locate book")
                          .setMessage(
                              "The saved file is unavailable or has changed. Choose "
                                  + book.optString("name")
                                  + " in the file picker.")
                          .setPositiveButton(
                              "Choose file…",
                              (d, w) ->
                                  activity.startActivityForResult(DocumentAccess.picker(uri), 1))
                          .setNegativeButton("Cancel", null)
                          .show();
                  });
            },
            "recent-book-open")
        .start();
  }

  private RecentBooks() {}
}
